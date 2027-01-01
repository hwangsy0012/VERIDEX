package com.veridex.app.viewmodel

import android.app.Application
import android.net.Uri
import android.util.Base64
import android.util.LruCache
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import com.veridex.app.bridge.AiConnectionTestReport
import com.veridex.app.bridge.AiProviderConfig
import com.veridex.app.bridge.BusinessCard
import com.veridex.app.bridge.DeviceLimitPayload
import com.veridex.app.bridge.DuplicateMatchDto
import com.veridex.app.bridge.MobileExtractionDto
import com.veridex.app.bridge.SearchHitDto
import com.veridex.app.bridge.SyncDeviceSlot
import com.veridex.app.bridge.SyncSettings
import com.veridex.app.bridge.VeridexHelpers
import com.veridex.app.bridge.VeridexRepository
import com.veridex.app.bridge.VeridexResult
import com.veridex.app.platform.AndroidCardActions
import com.veridex.app.platform.MlKitOcrEngine
import com.veridex.app.platform.PdfPageRenderer
import com.veridex.app.platform.SafFileBridge
import com.veridex.app.platform.SecureVault
import com.veridex.app.ui.components.PasswordDialogRequest
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.serialization.encodeToString
import java.io.File
import java.time.Instant
import java.util.UUID

data class BatchDraftItem(
    val id: String = UUID.randomUUID().toString(),
    val label: String,
    val frontBytes: ByteArray,
    val backBytes: ByteArray? = null,
    val card: BusinessCard,
    val logoBytes: ByteArray? = null,
    val portraitBytes: ByteArray? = null,
    val usedAi: Boolean = false,
    val notice: String? = null,
    val selected: Boolean = true,
)

data class PendingCardSave(
    val card: BusinessCard,
    val frontBytes: ByteArray?,
    val backBytes: ByteArray?,
    val logoBytes: ByteArray?,
    val portraitBytes: ByteArray?,
    val removeLogo: Boolean,
    val removePortrait: Boolean,
    val isNew: Boolean,
)

data class PendingSyncContext(
    val mode: String, // sqlite_file_db | local_folder | google_drive_api
    val stagingFile: File? = null,
    val safUri: Uri? = null,
    val displayName: String = "",
    val password: String? = null,
)

data class VeridexUiState(
    val isReady: Boolean = false,
    val isBusy: Boolean = false,
    val busyMessage: String? = null,
    val isDarkTheme: Boolean = false,
    val hits: List<SearchHitDto> = emptyList(),
    val companies: List<String> = emptyList(),
    val query: String = "",
    val onlyImportant: Boolean = false,
    val companyFilter: String = "",
    val memoTagFilter: String = "",
    val colorFamilyFilter: String = "",
    val sortOrder: String = "updated_desc",
    val selectedCard: BusinessCard? = null,
    val dirtyCount: Int = 0,
    val aiConfig: AiProviderConfig = AiProviderConfig(),
    val hasAiApiKey: Boolean = false,
    val aiTestReport: AiConnectionTestReport? = null,
    val isTestingAi: Boolean = false,
    val autoExtractOnImport: Boolean = true,
    val batchPrecisionMode: Boolean = false,
    val globalOverlayEnabled: Boolean = false,
    val globalOverlayOpacity: Float = VeridexHelpers.DEFAULT_GLOBAL_OVERLAY_OPACITY,
    val syncSettings: SyncSettings = SyncSettings(),
    val hasGdriveToken: Boolean = false,
    val hasCachedFileDbPassword: Boolean = false,
    val syncDevices: List<SyncDeviceSlot> = emptyList(),
    val lastSyncSummary: String? = null,
    val batchItems: List<BatchDraftItem> = emptyList(),
    val batchProgressText: String? = null,
    val isBatchProcessing: Boolean = false,
    val capturedFrontBytes: ByteArray? = null,
    val capturedBackBytes: ByteArray? = null,
    val pendingCameraTarget: String = "edit", // edit | batch
    val pendingPasswordDialog: PasswordDialogRequest? = null,
    val pendingDeviceLimit: DeviceLimitPayload? = null,
    val pendingDuplicates: List<DuplicateMatchDto> = emptyList(),
    val assetVersion: Int = 0,
)

class VeridexViewModel(application: Application) : AndroidViewModel(application) {
    private val appCtx = application.applicationContext
    private val dataDir = File(appCtx.filesDir, "data").apply { mkdirs() }
    private val stagingDir = File(appCtx.cacheDir, "veridex_staging").apply { mkdirs() }
    private val repo = VeridexRepository(dataDir.absolutePath)
    val vault = SecureVault(appCtx)

    private val assetCache = LruCache<String, ByteArray>(128)
    private var searchJob: Job? = null
    private var pendingCardSave: PendingCardSave? = null
    private var pendingSync: PendingSyncContext? = null
    private var pendingPasswordChangeMode = false
    private var pendingPasswordOldForChange: String? = null

    private val _uiState = MutableStateFlow(VeridexUiState())
    val uiState: StateFlow<VeridexUiState> = _uiState.asStateFlow()

    private val _messages = MutableSharedFlow<String>(extraBufferCapacity = 8)
    val messages: SharedFlow<String> = _messages.asSharedFlow()

    private val _pendingNavRoute = MutableSharedFlow<String>(extraBufferCapacity = 4)
    val pendingNavRoute: SharedFlow<String> = _pendingNavRoute.asSharedFlow()

    init {
        viewModelScope.launch {
            loadInitialState()
        }
    }

    private fun toast(msg: String) {
        _messages.tryEmit(msg)
    }

    private fun encodeB64(bytes: ByteArray): String = Base64.encodeToString(bytes, Base64.NO_WRAP)
    private fun decodeB64(b64: String?): ByteArray? =
        b64?.takeIf { it.isNotBlank() }?.let { runCatching { Base64.decode(it, Base64.DEFAULT) }.getOrNull() }

    private suspend fun loadInitialState() {
        val settings = repo.getAllSettings()
        val isDark = settings["theme_mode"] == "dark"
        val aiCfg = settings["ai_config_json"]?.let {
            runCatching { repo.json.decodeFromString<AiProviderConfig>(it) }.getOrNull()
        } ?: AiProviderConfig()
        val syncCfg = settings["sync_settings_json"]?.let {
            runCatching { repo.json.decodeFromString<SyncSettings>(it) }.getOrNull()
        } ?: SyncSettings()
        val autoExtract = settings["auto_extract_on_import"]?.let { it != "false" } ?: true
        val batchPrecision = settings["batch_precision_mode"] == "true"
        val globalOverlayOn = settings["global_overlay_enabled"] == "true"
        val globalOverlayVal = settings["global_overlay_opacity"]?.toFloatOrNull()
            ?.coerceIn(0f, VeridexHelpers.MAX_OVERLAY_OPACITY)
            ?: VeridexHelpers.DEFAULT_GLOBAL_OVERLAY_OPACITY
        val companies = repo.listCompanies()
        val devices = repo.listSyncDevices()
        val dirty = repo.getDirtyCount()
        val dbKeyId = syncCfg.sqliteSafUri.ifBlank { syncCfg.sqliteFilePath }

        _uiState.update {
            it.copy(
                isReady = true,
                isDarkTheme = isDark,
                aiConfig = aiCfg,
                hasAiApiKey = vault.hasAiApiKey(),
                autoExtractOnImport = autoExtract,
                batchPrecisionMode = batchPrecision,
                globalOverlayEnabled = globalOverlayOn,
                globalOverlayOpacity = globalOverlayVal,
                syncSettings = syncCfg,
                hasGdriveToken = vault.loadGdriveAccessToken() != null,
                hasCachedFileDbPassword = dbKeyId.isNotBlank() && vault.hasFileDbPassword(dbKeyId),
                syncDevices = devices,
                companies = companies,
                dirtyCount = dirty,
            )
        }
        refreshSearch()
    }

    suspend fun loadAssetBytes(cardId: String, filename: String): ByteArray? {
        val key = "$cardId/$filename"
        assetCache.get(key)?.let { return it }
        val loaded = repo.readAsset(cardId, filename)
        if (loaded != null) {
            assetCache.put(key, loaded)
        }
        return loaded
    }

    fun invalidateCardAssets(cardId: String) {
        val snap = assetCache.snapshot()
        snap.keys.filter { it.startsWith("$cardId/") }.forEach { assetCache.remove(it) }
        _uiState.update { it.copy(assetVersion = it.assetVersion + 1) }
    }

    fun refreshSearch(immediate: Boolean = false) {
        searchJob?.cancel()
        searchJob = viewModelScope.launch {
            if (!immediate) delay(90)
            val s = _uiState.value
            when (
                val res = repo.searchCards(
                    query = s.query,
                    onlyImportant = s.onlyImportant,
                    companyFilter = s.companyFilter.ifBlank { null },
                    memoTagFilter = s.memoTagFilter.ifBlank { null },
                    colorFamilyFilter = s.colorFamilyFilter.ifBlank { null },
                    sortOrder = s.sortOrder,
                )
            ) {
                is VeridexResult.Ok -> {
                    val dirty = repo.getDirtyCount()
                    val companies = repo.listCompanies()
                    val devices = repo.listSyncDevices()
                    _uiState.update {
                        it.copy(
                            hits = res.data,
                            dirtyCount = dirty,
                            companies = companies,
                            syncDevices = devices,
                        )
                    }
                }
                is VeridexResult.Err -> toast(res.message)
            }
        }
    }

    fun onQueryChange(q: String) {
        _uiState.update { it.copy(query = q) }
        refreshSearch()
    }

    fun toggleOnlyImportant() {
        _uiState.update { it.copy(onlyImportant = !it.onlyImportant) }
        refreshSearch(immediate = true)
    }

    fun setCompanyFilter(company: String) {
        _uiState.update { it.copy(companyFilter = company) }
        refreshSearch(immediate = true)
    }

    fun setMemoTagFilter(tag: String) {
        _uiState.update { it.copy(memoTagFilter = tag) }
        refreshSearch(immediate = true)
    }

    fun setColorFamilyFilter(family: String) {
        _uiState.update { it.copy(colorFamilyFilter = family) }
        refreshSearch(immediate = true)
    }

    fun setSortOrder(order: String) {
        _uiState.update { it.copy(sortOrder = order) }
        refreshSearch(immediate = true)
    }

    fun resetFilters() {
        _uiState.update {
            it.copy(
                query = "",
                onlyImportant = false,
                companyFilter = "",
                memoTagFilter = "",
                colorFamilyFilter = "",
            )
        }
        refreshSearch(immediate = true)
    }

    fun selectCard(cardId: String) {
        viewModelScope.launch {
            when (val res = repo.getCard(cardId)) {
                is VeridexResult.Ok -> _uiState.update { it.copy(selectedCard = res.data) }
                is VeridexResult.Err -> toast(res.message)
            }
        }
    }

    suspend fun getCardSuspend(cardId: String): BusinessCard? =
        (repo.getCard(cardId) as? VeridexResult.Ok)?.data

    fun deviceName(): String = _uiState.value.syncSettings.deviceName.ifBlank { "S23Ultra" }

    // ─── Memos ───────────────────────────────────────────────────────────────

    fun addMemo(cardId: String, fieldTag: String, content: String, isImportant: Boolean) {
        val trimmed = content.trim()
        if (trimmed.isEmpty()) return
        viewModelScope.launch {
            when (val r = repo.addMemo(cardId, fieldTag, trimmed, isImportant, deviceName())) {
                is VeridexResult.Ok -> {
                    selectCard(cardId)
                    refreshSearch(immediate = true)
                    toast(if (isImportant) "중요 메모가 저장되었습니다." else "메모가 저장되었습니다.")
                }
                is VeridexResult.Err -> toast(r.message)
            }
        }
    }

    fun updateMemo(cardId: String, memoId: String, fieldTag: String, content: String, isImportant: Boolean) {
        val trimmed = content.trim()
        if (trimmed.isEmpty()) return
        viewModelScope.launch {
            when (val r = repo.updateMemo(cardId, memoId, fieldTag, trimmed, isImportant, deviceName())) {
                is VeridexResult.Ok -> {
                    selectCard(cardId)
                    refreshSearch(immediate = true)
                    toast("메모를 수정했습니다.")
                }
                is VeridexResult.Err -> toast(r.message)
            }
        }
    }

    fun toggleMemoImportant(cardId: String, memoId: String, newValue: Boolean) {
        viewModelScope.launch {
            when (val r = repo.setMemoImportant(cardId, memoId, newValue, deviceName())) {
                is VeridexResult.Ok -> {
                    selectCard(cardId)
                    refreshSearch(immediate = true)
                }
                is VeridexResult.Err -> toast(r.message)
            }
        }
    }

    fun deleteMemo(cardId: String, memoId: String) {
        viewModelScope.launch {
            when (val r = repo.deleteMemo(cardId, memoId, deviceName())) {
                is VeridexResult.Ok -> {
                    selectCard(cardId)
                    refreshSearch(immediate = true)
                    toast("메모를 삭제했습니다.")
                }
                is VeridexResult.Err -> toast(r.message)
            }
        }
    }

    // ─── Card CRUD & Duplicate Merge ─────────────────────────────────────────

    fun saveCard(
        save: PendingCardSave,
        forceSkipDuplicateCheck: Boolean = false,
        onSaved: (BusinessCard) -> Unit = {},
    ) {
        viewModelScope.launch {
            val now = Instant.now().toString()
            val prepared = save.card.copy(
                id = save.card.id.ifBlank { UUID.randomUUID().toString() },
                createdAt = save.card.createdAt.ifBlank { now },
                updatedAt = now,
                lastModifiedDevice = deviceName(),
            )
            _uiState.update { it.copy(isBusy = true, busyMessage = "명함을 저장하는 중...") }
            val res = repo.upsertCard(
                card = prepared,
                markDirty = true,
                checkDuplicates = save.isNew && !forceSkipDuplicateCheck,
                frontPngB64 = save.frontBytes?.let(::encodeB64),
                backPngB64 = save.backBytes?.let(::encodeB64),
                logoPngB64 = save.logoBytes?.let(::encodeB64),
                portraitPngB64 = save.portraitBytes?.let(::encodeB64),
                removeLogo = save.removeLogo,
                removePortrait = save.removePortrait,
            )
            _uiState.update { it.copy(isBusy = false, busyMessage = null) }
            when (res) {
                is VeridexResult.Ok -> {
                    invalidateCardAssets(res.data.id)
                    _uiState.update {
                        it.copy(
                            selectedCard = res.data,
                            capturedFrontBytes = null,
                            capturedBackBytes = null,
                            pendingDuplicates = emptyList(),
                        )
                    }
                    pendingCardSave = null
                    refreshSearch(immediate = true)
                    toast("명함이 저장되었습니다. (로컬 우선 보관)")
                    onSaved(res.data)
                }
                is VeridexResult.Err -> {
                    if (res.code == "DUPLICATE_DETECTED") {
                        pendingCardSave = save.copy(card = prepared)
                        _uiState.update { it.copy(pendingDuplicates = repo.parseDuplicates(res.extra)) }
                    } else {
                        toast(res.message)
                    }
                }
            }
        }
    }

    fun resolveDuplicateMerge(existingCardId: String, onSaved: (BusinessCard) -> Unit = {}) {
        val pending = pendingCardSave ?: return
        viewModelScope.launch {
            _uiState.update { it.copy(pendingDuplicates = emptyList(), isBusy = true, busyMessage = "중복 명함 병합 중...") }
            val res = repo.mergeDuplicate(existingCardId, pending.card, deviceName())
            _uiState.update { it.copy(isBusy = false, busyMessage = null) }
            when (res) {
                is VeridexResult.Ok -> {
                    pendingCardSave = null
                    invalidateCardAssets(res.data.id)
                    _uiState.update { it.copy(selectedCard = res.data) }
                    refreshSearch(immediate = true)
                    toast("기존 명함과 병합했습니다.")
                    onSaved(res.data)
                }
                is VeridexResult.Err -> toast(res.message)
            }
        }
    }

    fun resolveDuplicateSaveSeparate(onSaved: (BusinessCard) -> Unit = {}) {
        val pending = pendingCardSave ?: return
        _uiState.update { it.copy(pendingDuplicates = emptyList()) }
        saveCard(pending, forceSkipDuplicateCheck = true, onSaved = onSaved)
    }

    fun dismissDuplicateDialog() {
        pendingCardSave = null
        _uiState.update { it.copy(pendingDuplicates = emptyList()) }
    }

    fun deleteCard(cardId: String, onDeleted: () -> Unit = {}) {
        viewModelScope.launch {
            when (val r = repo.softDeleteCard(cardId, deviceName())) {
                is VeridexResult.Ok -> {
                    invalidateCardAssets(cardId)
                    if (_uiState.value.selectedCard?.id == cardId) {
                        _uiState.update { it.copy(selectedCard = null) }
                    }
                    refreshSearch(immediate = true)
                    toast("명함을 삭제했습니다.")
                    onDeleted()
                }
                is VeridexResult.Err -> toast(r.message)
            }
        }
    }

    fun updateCardOverlayOpacity(card: BusinessCard, opacity: Float) {
        val clamped = opacity.coerceIn(0f, VeridexHelpers.MAX_OVERLAY_OPACITY)
        val updated = card.copy(visualTheme = card.visualTheme.copy(overlayOpacity = clamped))
        _uiState.update { it.copy(selectedCard = updated) }
        viewModelScope.launch {
            repo.upsertCard(updated, markDirty = true)
            refreshSearch(immediate = true)
        }
    }

    // ─── Camera / Extraction / Rotate / Re-extract ───────────────────────────

    fun setPendingCameraTarget(target: String) {
        _uiState.update { it.copy(pendingCameraTarget = target) }
    }

    fun setCapturedImage(isFront: Boolean, bytes: ByteArray) {
        _uiState.update {
            if (isFront) it.copy(capturedFrontBytes = bytes)
            else it.copy(capturedBackBytes = bytes)
        }
    }

    fun clearCapturedImages() {
        _uiState.update { it.copy(capturedFrontBytes = null, capturedBackBytes = null) }
    }

    suspend fun extractCardSmart(imageBytes: ByteArray): MobileExtractionDto? {
        val b64 = encodeB64(imageBytes)
        val cfg = _uiState.value.aiConfig
        val apiKey = vault.loadAiApiKey()

        if (cfg.mode != "local_only" && !apiKey.isNullOrBlank()) {
            when (val aiRes = repo.extractCardWithAi(b64, cfg, apiKey)) {
                is VeridexResult.Ok -> {
                    if (aiRes.data.usedAi) return aiRes.data
                }
                is VeridexResult.Err -> {
                    // Fall through to on-device ML Kit OCR
                }
            }
        }

        // On-device ML Kit Korean + Latin OCR -> shared Rust parser & visual extractor
        val ocrLines = MlKitOcrEngine.recognizeLines(imageBytes)
        return when (val localRes = repo.extractCardWithExternalOcr(b64, ocrLines)) {
            is VeridexResult.Ok -> localRes.data.copy(
                fallbackNotice = if (cfg.mode != "local_only" && !apiKey.isNullOrBlank()) {
                    "외부 AI 응답 실패로 온디바이스 ML Kit OCR로 추출했습니다."
                } else {
                    "온디바이스 ML Kit 한국어/영문 OCR로 추출했습니다."
                },
            )
            is VeridexResult.Err -> {
                toast(localRes.message)
                null
            }
        }
    }

    fun reextractExistingCard(cardId: String, side: String) {
        viewModelScope.launch {
            val card = getCardSuspend(cardId) ?: return@launch
            val filename = if (side == "back") "original_back.png" else (card.assets.originalFront ?: "original.png")
            val bytes = loadAssetBytes(cardId, filename)
            if (bytes == null) {
                toast("저장된 ${if (side == "back") "뒷면" else "앞면"} 원본 이미지가 없습니다.")
                return@launch
            }
            _uiState.update { it.copy(isBusy = true, busyMessage = "명함을 다시 추출하는 중...") }
            val ext = extractCardSmart(bytes)
            _uiState.update { it.copy(isBusy = false, busyMessage = null) }
            if (ext != null) {
                val updated = if (side == "back") {
                    val fp = com.veridex.app.bridge.ForeignProfile(
                        name = ext.profile.name,
                        credentials = ext.profile.credentials,
                        company = ext.profile.company,
                        department = ext.profile.department,
                        title = ext.profile.title,
                        secondaryAffiliations = ext.profile.secondaryAffiliations,
                        mobiles = ext.profile.mobiles,
                        phones = ext.profile.phones,
                        directPhones = ext.profile.directPhones,
                        faxes = ext.profile.faxes,
                        emails = ext.profile.emails,
                        postalCode = ext.profile.postalCode,
                        addresses = ext.profile.addresses,
                        websites = ext.profile.websites,
                        snsLinks = ext.profile.snsLinks,
                        businessAreas = ext.profile.businessAreas,
                        careerHistory = ext.profile.careerHistory,
                        slogan = ext.profile.slogan,
                        rawOcrText = ext.profile.rawOcrText,
                    )
                    card.copy(profile = card.profile.copy(foreignProfile = fp))
                } else {
                    card.copy(
                        profile = ext.profile.copy(foreignProfile = card.profile.foreignProfile),
                        visualTheme = ext.visualTheme.copy(overlayOpacity = card.visualTheme.overlayOpacity),
                    )
                }
                saveCard(
                    PendingCardSave(
                        card = updated,
                        frontBytes = if (side == "front") decodeB64(ext.rectifiedPngB64) else null,
                        backBytes = if (side == "back") decodeB64(ext.rectifiedPngB64) else null,
                        logoBytes = if (side == "front") decodeB64(ext.logoPngB64) else null,
                        portraitBytes = if (side == "front") decodeB64(ext.portraitPngB64) else null,
                        removeLogo = false,
                        removePortrait = false,
                        isNew = false,
                    ),
                )
            }
        }
    }

    fun rotateAndSaveCardAsset(cardId: String, side: String, turnsCw: Int) {
        viewModelScope.launch {
            val card = getCardSuspend(cardId)
            val filename = if (side == "back") "original_back.png" else (card?.assets?.originalFront ?: "original.png")
            val current = loadAssetBytes(cardId, filename) ?: run {
                toast("회전할 원본 이미지가 없습니다.")
                return@launch
            }
            _uiState.update { it.copy(isBusy = true, busyMessage = "이미지 회전 저장 중...") }
            val rotated = withContext(Dispatchers.Default) {
                SafFileBridge.rotateBitmapBytesPng(current, (turnsCw * 90).toFloat())
            }
            val saved = repo.saveAsset(cardId, filename, rotated)
            _uiState.update { it.copy(isBusy = false, busyMessage = null) }
            if (saved) {
                invalidateCardAssets(cardId)
                toast("회전된 원본을 저장했습니다.")
            } else {
                toast("이미지 저장에 실패했습니다.")
            }
        }
    }

    fun autoRectifyCardFront(cardId: String, onDone: () -> Unit = {}) {
        viewModelScope.launch {
            val frontName = getCardSuspend(cardId)?.assets?.originalFront ?: "original.png"
            val current = loadAssetBytes(cardId, frontName) ?: run {
                toast("보정할 앞면 원본 이미지가 없습니다.")
                return@launch
            }
            _uiState.update { it.copy(isBusy = true, busyMessage = "자동 투시·수평 보정 중...") }
            val res = repo.autoRectifyImage(encodeB64(current))
            _uiState.update { it.copy(isBusy = false, busyMessage = null) }
            when (res) {
                is VeridexResult.Ok -> {
                    val rectified = decodeB64(res.data)
                    if (rectified != null && repo.saveAsset(cardId, frontName, rectified)) {
                        invalidateCardAssets(cardId)
                        toast("앞면 원본을 자동 보정했습니다.")
                        onDone()
                    } else {
                        toast("보정 이미지 저장에 실패했습니다.")
                    }
                }
                is VeridexResult.Err -> toast(res.message)
            }
        }
    }

    fun applyCropInspection(
        cardId: String,
        originalBytes: ByteArray,
        logoBbox: List<Float>?,
        portraitBbox: List<Float>?,
        transparentLogo: Boolean,
        eyedropperHex: String?,
        backgroundType: String,
        onDone: () -> Unit,
    ) {
        viewModelScope.launch {
            _uiState.update { it.copy(isBusy = true, busyMessage = "영역 및 테마 재추출 중...") }
            val res = repo.cropAndReextractVisual(
                originalB64 = encodeB64(originalBytes),
                logoBbox = logoBbox,
                portraitBbox = portraitBbox,
                transparentLogo = transparentLogo,
                eyedropperHex = eyedropperHex,
                backgroundType = backgroundType,
            )
            when (res) {
                is VeridexResult.Ok -> {
                    val card = getCardSuspend(cardId)
                    if (card != null) {
                        val updated = card.copy(
                            assets = card.assets.copy(
                                cropRegions = com.veridex.app.bridge.CropRegions(
                                    logoBbox = res.data.logoBbox,
                                    portraitBbox = res.data.portraitBbox,
                                ),
                            ),
                            visualTheme = res.data.theme.copy(overlayOpacity = card.visualTheme.overlayOpacity),
                        )
                        saveCard(
                            PendingCardSave(
                                card = updated,
                                frontBytes = null,
                                backBytes = null,
                                logoBytes = decodeB64(res.data.logoPngB64),
                                portraitBytes = decodeB64(res.data.portraitPngB64),
                                removeLogo = logoBbox == null,
                                removePortrait = portraitBbox == null,
                                isNew = false,
                            ),
                        ) {
                            onDone()
                        }
                    } else {
                        _uiState.update { it.copy(isBusy = false, busyMessage = null) }
                    }
                }
                is VeridexResult.Err -> {
                    _uiState.update { it.copy(isBusy = false, busyMessage = null) }
                    toast(res.message)
                }
            }
        }
    }

    // ─── Batch Import (multi-image / multi-page PDF / up to 12 cards per sheet) ─

    fun importBatchUris(uris: List<Uri>) {
        if (uris.isEmpty()) return
        viewModelScope.launch {
            _uiState.update { it.copy(isBatchProcessing = true, batchProgressText = "파일을 불러오는 중...") }
            val rawPages = mutableListOf<Pair<String, ByteArray>>()
            for (uri in uris) {
                val name = SafFileBridge.queryDisplayName(appCtx, uri)
                if (SafFileBridge.isPdf(appCtx, uri)) {
                    val pages = PdfPageRenderer.renderUriPagesToPng(appCtx, uri, maxPages = 20)
                    pages.forEachIndexed { idx, bytes ->
                        rawPages.add("$name p.${idx + 1}" to bytes)
                    }
                } else {
                    val bytes = SafFileBridge.readNormalizedImagePng(appCtx, uri)
                    if (bytes != null) rawPages.add(name to bytes)
                }
            }
            processBatchSheets(rawPages)
        }
    }

    fun addBatchSingleImage(label: String, bytes: ByteArray) {
        viewModelScope.launch {
            _uiState.update { it.copy(isBatchProcessing = true, batchProgressText = "명함 분석 중...") }
            processBatchSheets(listOf(label to bytes))
        }
    }

    private suspend fun processBatchSheets(sheets: List<Pair<String, ByteArray>>) {
        val usePrecision = _uiState.value.batchPrecisionMode
        val apiKey = vault.loadAiApiKey()
        val cfg = _uiState.value.aiConfig
        val created = mutableListOf<BatchDraftItem>()

        sheets.forEachIndexed { sheetIdx, (label, bytes) ->
            _uiState.update {
                it.copy(batchProgressText = "시트 ${sheetIdx + 1}/${sheets.size} 분석 중: $label")
            }
            val b64 = encodeB64(bytes)

            if (usePrecision && !apiKey.isNullOrBlank()) {
                val aiSheet = repo.extractSheetCardsAi(b64, cfg, apiKey, maxCards = 12)
                if (aiSheet is VeridexResult.Ok && aiSheet.data.cards.isNotEmpty()) {
                    aiSheet.data.cards.forEachIndexed { idx, cardDto ->
                        val ext = cardDto.extraction
                        val front = decodeB64(ext.rectifiedPngB64) ?: bytes
                        created.add(
                            BatchDraftItem(
                                label = "$label #${idx + 1}",
                                frontBytes = front,
                                card = BusinessCard(
                                    id = UUID.randomUUID().toString(),
                                    profile = ext.profile,
                                    visualTheme = ext.visualTheme.copy(
                                        overlayOpacity = _uiState.value.globalOverlayOpacity,
                                    ),
                                    lastModifiedDevice = deviceName(),
                                ),
                                logoBytes = decodeB64(ext.logoPngB64),
                                portraitBytes = decodeB64(ext.portraitPngB64),
                                usedAi = ext.usedAi,
                                notice = ext.fallbackNotice,
                            ),
                        )
                    }
                    return@forEachIndexed
                }
            }

            // Local 12-card split fallback + per-card ML Kit OCR (or AI single card)
            val localSheet = repo.detectSheetCardsLocal(b64, maxCards = 12)
            val splitImages = when {
                localSheet is VeridexResult.Ok && localSheet.data.cards.isNotEmpty() ->
                    localSheet.data.cards.mapNotNull { c -> decodeB64(c.imageB64)?.let { "${label} #${c.index + 1}" to it } }
                else -> listOf(label to bytes)
            }

            splitImages.forEachIndexed { idx, (subLabel, subBytes) ->
                _uiState.update {
                    it.copy(batchProgressText = "시트 ${sheetIdx + 1}/${sheets.size} · 카드 ${idx + 1}/${splitImages.size} 추출 중...")
                }
                val ext = extractCardSmart(subBytes)
                if (ext != null) {
                    created.add(
                        BatchDraftItem(
                            label = subLabel,
                            frontBytes = decodeB64(ext.rectifiedPngB64) ?: subBytes,
                            card = BusinessCard(
                                id = UUID.randomUUID().toString(),
                                profile = ext.profile,
                                visualTheme = ext.visualTheme.copy(
                                    overlayOpacity = _uiState.value.globalOverlayOpacity,
                                ),
                                lastModifiedDevice = deviceName(),
                            ),
                            logoBytes = decodeB64(ext.logoPngB64),
                            portraitBytes = decodeB64(ext.portraitPngB64),
                            usedAi = ext.usedAi,
                            notice = ext.fallbackNotice,
                        ),
                    )
                }
            }
        }

        _uiState.update {
            it.copy(
                batchItems = it.batchItems + created,
                isBatchProcessing = false,
                batchProgressText = null,
            )
        }
        toast("${created.size}장의 명함을 일괄 추출했습니다.")
    }

    fun toggleBatchItemSelected(id: String) {
        _uiState.update { s ->
            s.copy(batchItems = s.batchItems.map { if (it.id == id) it.copy(selected = !it.selected) else it })
        }
    }

    fun removeBatchItem(id: String) {
        _uiState.update { s -> s.copy(batchItems = s.batchItems.filterNot { it.id == id }) }
    }

    fun rotateAndReextractBatchItem(id: String) {
        val target = _uiState.value.batchItems.firstOrNull { it.id == id } ?: return
        viewModelScope.launch {
            _uiState.update { it.copy(isBatchProcessing = true, batchProgressText = "90° 회전 후 재추출 중...") }
            val rotated = withContext(Dispatchers.Default) {
                SafFileBridge.rotateBitmapBytesPng(target.frontBytes, 90f)
            }
            val ext = extractCardSmart(rotated)
            _uiState.update { s ->
                s.copy(
                    isBatchProcessing = false,
                    batchProgressText = null,
                    batchItems = s.batchItems.map { item ->
                        if (item.id == id) {
                            if (ext != null) {
                                item.copy(
                                    frontBytes = decodeB64(ext.rectifiedPngB64) ?: rotated,
                                    card = item.card.copy(
                                        profile = ext.profile.copy(foreignProfile = item.card.profile.foreignProfile),
                                        visualTheme = ext.visualTheme.copy(overlayOpacity = item.card.visualTheme.overlayOpacity),
                                    ),
                                    logoBytes = decodeB64(ext.logoPngB64),
                                    portraitBytes = decodeB64(ext.portraitPngB64),
                                    usedAi = ext.usedAi,
                                )
                            } else {
                                item.copy(frontBytes = rotated)
                            }
                        } else {
                            item
                        }
                    },
                )
            }
        }
    }

    fun attachBackToBatchItem(id: String, uri: Uri) {
        viewModelScope.launch {
            val bytes = SafFileBridge.readNormalizedImagePng(appCtx, uri) ?: return@launch
            _uiState.update { it.copy(isBatchProcessing = true, batchProgressText = "뒷면 이미지 분석 중...") }
            val ext = extractCardSmart(bytes)
            _uiState.update { s ->
                s.copy(
                    isBatchProcessing = false,
                    batchProgressText = null,
                    batchItems = s.batchItems.map { item ->
                        if (item.id == id) {
                            val fp = ext?.let {
                                com.veridex.app.bridge.ForeignProfile(
                                    name = it.profile.name,
                                    credentials = it.profile.credentials,
                                    company = it.profile.company,
                                    department = it.profile.department,
                                    title = it.profile.title,
                                    mobiles = it.profile.mobiles,
                                    phones = it.profile.phones,
                                    directPhones = it.profile.directPhones,
                                    faxes = it.profile.faxes,
                                    emails = it.profile.emails,
                                    postalCode = it.profile.postalCode,
                                    addresses = it.profile.addresses,
                                    websites = it.profile.websites,
                                    snsLinks = it.profile.snsLinks,
                                    slogan = it.profile.slogan,
                                    rawOcrText = it.profile.rawOcrText,
                                )
                            }
                            item.copy(
                                backBytes = bytes,
                                card = item.card.copy(profile = item.card.profile.copy(foreignProfile = fp)),
                            )
                        } else {
                            item
                        }
                    },
                )
            }
        }
    }

    fun saveSelectedBatchItems(onDone: () -> Unit) {
        val selected = _uiState.value.batchItems.filter { it.selected }
        if (selected.isEmpty()) {
            toast("저장할 명함을 선택해 주세요.")
            return
        }
        viewModelScope.launch {
            _uiState.update { it.copy(isBatchProcessing = true, batchProgressText = "일괄 저장 중...") }
            var savedCount = 0
            selected.forEachIndexed { idx, item ->
                _uiState.update { it.copy(batchProgressText = "저장 중 (${idx + 1}/${selected.size})") }
                val res = repo.upsertCard(
                    card = item.card.copy(
                        id = UUID.randomUUID().toString(),
                        createdAt = Instant.now().toString(),
                        updatedAt = Instant.now().toString(),
                        lastModifiedDevice = deviceName(),
                    ),
                    markDirty = true,
                    checkDuplicates = false,
                    frontPngB64 = encodeB64(item.frontBytes),
                    backPngB64 = item.backBytes?.let(::encodeB64),
                    logoPngB64 = item.logoBytes?.let(::encodeB64),
                    portraitPngB64 = item.portraitBytes?.let(::encodeB64),
                )
                if (res is VeridexResult.Ok) savedCount++
            }
            _uiState.update {
                it.copy(
                    batchItems = it.batchItems.filterNot { item -> item.selected },
                    isBatchProcessing = false,
                    batchProgressText = null,
                )
            }
            refreshSearch(immediate = true)
            toast("${savedCount}장의 명함을 저장했습니다.")
            onDone()
        }
    }

    // ─── Settings / Theme / Overlay / AI ─────────────────────────────────────

    fun setDarkTheme(dark: Boolean) {
        _uiState.update { it.copy(isDarkTheme = dark) }
        viewModelScope.launch { repo.setSetting("theme_mode", if (dark) "dark" else "light") }
    }

    fun setAutoExtractOnImport(enabled: Boolean) {
        _uiState.update { it.copy(autoExtractOnImport = enabled) }
        viewModelScope.launch { repo.setSetting("auto_extract_on_import", enabled.toString()) }
    }

    fun setBatchPrecisionMode(enabled: Boolean) {
        _uiState.update { it.copy(batchPrecisionMode = enabled) }
        viewModelScope.launch { repo.setSetting("batch_precision_mode", enabled.toString()) }
    }

    fun setGlobalOverlayEnabled(enabled: Boolean) {
        _uiState.update { it.copy(globalOverlayEnabled = enabled) }
        viewModelScope.launch { repo.setSetting("global_overlay_enabled", enabled.toString()) }
    }

    fun setGlobalOverlayOpacity(value: Float) {
        val clamped = value.coerceIn(0f, VeridexHelpers.MAX_OVERLAY_OPACITY)
        _uiState.update { it.copy(globalOverlayOpacity = clamped) }
        viewModelScope.launch { repo.setSetting("global_overlay_opacity", "%.3f".format(clamped)) }
    }

    fun applyGlobalOverlayToAllCards() {
        viewModelScope.launch {
            val opacity = _uiState.value.globalOverlayOpacity
            when (val r = repo.applyOverlayToAllCards(opacity, deviceName())) {
                is VeridexResult.Ok -> {
                    refreshSearch(immediate = true)
                    _uiState.value.selectedCard?.let { selectCard(it.id) }
                    toast("전체 ${r.data}장의 명함 오버레이 투명도를 ${(opacity * 100).toInt()}%로 일괄 적용했습니다.")
                }
                is VeridexResult.Err -> toast(r.message)
            }
        }
    }

    fun saveAiSettings(cfg: AiProviderConfig, apiKeyInput: String?) {
        _uiState.update { it.copy(aiConfig = cfg) }
        if (apiKeyInput != null) {
            vault.saveAiApiKey(apiKeyInput)
            _uiState.update { it.copy(hasAiApiKey = vault.hasAiApiKey()) }
        }
        viewModelScope.launch {
            repo.setSetting("ai_config_json", repo.json.encodeToString(cfg))
            toast("AI 추출 설정을 저장했습니다.")
        }
    }

    fun clearAiApiKey() {
        vault.deleteAiApiKey()
        _uiState.update { it.copy(hasAiApiKey = false, aiTestReport = null) }
        toast("저장된 API 키를 삭제했습니다.")
    }

    fun testAiConnection() {
        viewModelScope.launch {
            _uiState.update { it.copy(isTestingAi = true) }
            val res = repo.testAiConnection(_uiState.value.aiConfig, vault.loadAiApiKey())
            _uiState.update {
                it.copy(
                    isTestingAi = false,
                    aiTestReport = (res as? VeridexResult.Ok)?.data,
                )
            }
            if (res is VeridexResult.Err) toast(res.message)
        }
    }

    // ─── Sync Settings / Encrypted .vdxdb / 5-Device Tracking ────────────────

    fun updateSyncSettings(settings: SyncSettings, gdriveTokenInput: String? = null) {
        if (gdriveTokenInput != null) {
            vault.saveGdriveAccessToken(gdriveTokenInput)
        }
        val dbKeyId = settings.sqliteSafUri.ifBlank { settings.sqliteFilePath }
        _uiState.update {
            it.copy(
                syncSettings = settings,
                hasGdriveToken = vault.loadGdriveAccessToken() != null,
                hasCachedFileDbPassword = dbKeyId.isNotBlank() && vault.hasFileDbPassword(dbKeyId),
            )
        }
        viewModelScope.launch {
            repo.setSetting("sync_settings_json", repo.json.encodeToString(settings))
        }
    }

    fun attachSafFileDb(uri: Uri) {
        SafFileBridge.persistReadWritePermission(appCtx, uri)
        val display = SafFileBridge.queryDisplayName(appCtx, uri)
        val updated = _uiState.value.syncSettings.copy(
            mode = "sqlite_file_db",
            sqliteSafUri = uri.toString(),
            sqliteFilePath = display,
        )
        updateSyncSettings(updated)
        toast("경량 파일 DB 연결됨: $display")
    }

    fun clearCachedFileDbPassword() {
        val s = _uiState.value.syncSettings
        val id = s.sqliteSafUri.ifBlank { s.sqliteFilePath }
        if (id.isNotBlank()) {
            vault.deleteFileDbPassword(id)
            _uiState.update { it.copy(hasCachedFileDbPassword = false) }
            toast("저장된 파일 DB 암호를 삭제했습니다.")
        }
    }

    fun requestChangeFileDbPassword() {
        val s = _uiState.value.syncSettings
        val uriStr = s.sqliteSafUri
        if (uriStr.isBlank()) {
            toast("먼저 .vdxdb / .sqlite 파일을 선택해 주세요.")
            return
        }
        val id = uriStr.ifBlank { s.sqliteFilePath }
        pendingPasswordChangeMode = true
        pendingPasswordOldForChange = vault.loadFileDbPassword(id)
        _uiState.update {
            it.copy(
                pendingPasswordDialog = PasswordDialogRequest(
                    displayName = s.sqliteFilePath.ifBlank { "veridex.vdxdb" },
                    isExistingEncrypted = false,
                    isChangeMode = true,
                ),
            )
        }
    }

    fun evictDeviceFromSettings(name: String) {
        viewModelScope.launch {
            when (val r = repo.evictSyncDevice(name)) {
                is VeridexResult.Ok -> {
                    _uiState.update { it.copy(syncDevices = r.data) }
                    toast("디바이스 '$name' 슬롯을 제거했습니다.")
                }
                is VeridexResult.Err -> toast(r.message)
            }
        }
    }

    fun triggerSyncNow(evictDevice: String? = null) {
        val s = _uiState.value.syncSettings
        when (s.mode) {
            "disabled" -> toast("동기화가 비활성화되어 있습니다. 설정 > 저장/동기화에서 방식을 선택하세요.")
            "sqlite_file_db" -> startSafFileDbSync(s, evictDevice)
            "local_folder" -> startLocalFolderSync(s, evictDevice)
            "google_drive_api" -> startGoogleDriveSync(s, evictDevice)
            else -> toast("지원하지 않는 동기화 모드입니다.")
        }
    }

    private fun startSafFileDbSync(s: SyncSettings, evictDevice: String?) {
        val uriStr = s.sqliteSafUri
        if (uriStr.isBlank()) {
            toast("먼저 설정에서 경량 파일 DB(.vdxdb / .sqlite)를 선택해 주세요.")
            return
        }
        val uri = Uri.parse(uriStr)
        val display = s.sqliteFilePath.ifBlank { SafFileBridge.queryDisplayName(appCtx, uri) }
        val keyId = uriStr

        viewModelScope.launch {
            _uiState.update { it.copy(isBusy = true, busyMessage = "경량 파일 DB 준비 중...") }
            val staged = File(stagingDir, "sync_${keyId.hashCode().toUInt()}.vdxdb")
            val copied = SafFileBridge.copyUriToFile(appCtx, uri, staged)
            if (!copied || (staged.exists() && staged.length() == 0L)) {
                // Brand-new empty SAF CreateDocument file: remove so Rust creates a fresh DB
                if (staged.exists()) staged.delete()
            }
            val status = if (staged.exists() && staged.length() > 0L) {
                repo.inspectFileDb(staged.absolutePath)
            } else {
                "not_found"
            }
            val cachedPw = vault.loadFileDbPassword(keyId)

            val ctx = PendingSyncContext(
                mode = "sqlite_file_db",
                stagingFile = staged,
                safUri = uri,
                displayName = display,
                password = cachedPw,
            )
            pendingSync = ctx

            if ((status == "encrypted_vault" || (status == "not_found" && s.sqliteEncrypted)) && cachedPw.isNullOrBlank()) {
                _uiState.update {
                    it.copy(
                        isBusy = false,
                        busyMessage = null,
                        pendingPasswordDialog = PasswordDialogRequest(
                            displayName = display,
                            isExistingEncrypted = status == "encrypted_vault",
                            isChangeMode = false,
                        ),
                    )
                }
                return@launch
            }
            executeFileDbSync(ctx, cachedPw, evictDevice)
        }
    }

    fun onPasswordDialogConfirm(password: String) {
        val s = _uiState.value.syncSettings
        val keyId = s.sqliteSafUri.ifBlank { s.sqliteFilePath }
        _uiState.update { it.copy(pendingPasswordDialog = null) }

        if (pendingPasswordChangeMode) {
            pendingPasswordChangeMode = false
            val oldPw = pendingPasswordOldForChange
            pendingPasswordOldForChange = null
            viewModelScope.launch {
                val uri = Uri.parse(s.sqliteSafUri)
                val staged = File(stagingDir, "chgpw_${keyId.hashCode().toUInt()}.vdxdb")
                SafFileBridge.copyUriToFile(appCtx, uri, staged)
                _uiState.update { it.copy(isBusy = true, busyMessage = "파일 DB 암호 변경 중...") }
                val res = repo.changeFileDbPassword(staged.absolutePath, oldPw, password)
                if (res is VeridexResult.Ok) {
                    val written = SafFileBridge.writeFileToUri(appCtx, staged, uri)
                    if (written) {
                        vault.saveFileDbPassword(keyId, password)
                        _uiState.update { it.copy(isBusy = false, busyMessage = null, hasCachedFileDbPassword = true) }
                        toast("파일 DB 암호를 변경하고 Keystore에 저장했습니다.")
                    } else {
                        _uiState.update { it.copy(isBusy = false, busyMessage = null) }
                        toast("변경된 파일을 원본 위치에 다시 저장하지 못했습니다.")
                    }
                } else if (res is VeridexResult.Err) {
                    _uiState.update { it.copy(isBusy = false, busyMessage = null) }
                    toast(res.message)
                }
            }
            return
        }

        val ctx = pendingSync ?: return
        vault.saveFileDbPassword(keyId, password)
        _uiState.update { it.copy(hasCachedFileDbPassword = true) }
        viewModelScope.launch {
            executeFileDbSync(ctx.copy(password = password), password, null)
        }
    }

    fun dismissPasswordDialog() {
        pendingPasswordChangeMode = false
        pendingPasswordOldForChange = null
        _uiState.update { it.copy(pendingPasswordDialog = null) }
    }

    private suspend fun executeFileDbSync(
        ctx: PendingSyncContext,
        password: String?,
        evictDevice: String?,
    ) {
        val staged = ctx.stagingFile ?: return
        val uri = ctx.safUri ?: return
        _uiState.update { it.copy(isBusy = true, busyMessage = "경량 파일 DB 동기화 중...") }
        val res = repo.syncFileDb(staged.absolutePath, password, deviceName(), evictDevice)
        when (res) {
            is VeridexResult.Ok -> {
                val writeOk = SafFileBridge.writeFileToUri(appCtx, staged, uri)
                _uiState.update {
                    it.copy(
                        isBusy = false,
                        busyMessage = null,
                        lastSyncSummary = if (writeOk) res.data.summaryKo else "${res.data.summaryKo} (원본 쓰기 권한 확인 필요)",
                    )
                }
                pendingSync = null
                refreshSearch(immediate = true)
                _uiState.value.selectedCard?.let { selectCard(it.id) }
                toast(res.data.summaryKo)
            }
            is VeridexResult.Err -> {
                _uiState.update { it.copy(isBusy = false, busyMessage = null) }
                when (res.code) {
                    "PASSWORD_REQUIRED", "INVALID_PASSWORD" -> {
                        val keyId = uri.toString()
                        vault.deleteFileDbPassword(keyId)
                        _uiState.update {
                            it.copy(
                                hasCachedFileDbPassword = false,
                                pendingPasswordDialog = PasswordDialogRequest(
                                    displayName = ctx.displayName,
                                    isExistingEncrypted = true,
                                    isChangeMode = false,
                                    errorHint = res.message,
                                ),
                            )
                        }
                    }
                    "DEVICE_LIMIT_REACHED" -> {
                        val limit = repo.parseDeviceLimit(res.extra)
                        _uiState.update { it.copy(pendingDeviceLimit = limit) }
                    }
                    else -> toast(res.message)
                }
            }
        }
    }

    private fun startLocalFolderSync(s: SyncSettings, evictDevice: String?) {
        val folder = s.localFolderPath.ifBlank { File(appCtx.getExternalFilesDir(null), "veridex_sync").absolutePath }
        pendingSync = PendingSyncContext(mode = "local_folder")
        viewModelScope.launch {
            _uiState.update { it.copy(isBusy = true, busyMessage = "로컬 폴더 동기화 중...") }
            val res = repo.syncFolder(folder, deviceName(), evictDevice)
            _uiState.update { it.copy(isBusy = false, busyMessage = null) }
            when (res) {
                is VeridexResult.Ok -> {
                    _uiState.update { it.copy(lastSyncSummary = res.data.summaryKo) }
                    refreshSearch(immediate = true)
                    _uiState.value.selectedCard?.let { selectCard(it.id) }
                    toast(res.data.summaryKo)
                }
                is VeridexResult.Err -> {
                    if (res.code == "DEVICE_LIMIT_REACHED") {
                        _uiState.update { it.copy(pendingDeviceLimit = repo.parseDeviceLimit(res.extra)) }
                    } else {
                        toast(res.message)
                    }
                }
            }
        }
    }

    private fun startGoogleDriveSync(s: SyncSettings, evictDevice: String?) {
        val token = vault.loadGdriveAccessToken()
        if (token.isNullOrBlank()) {
            toast("설정 > 저장/동기화에서 Google Drive OAuth Access Token을 입력해 주세요.")
            return
        }
        pendingSync = PendingSyncContext(mode = "google_drive_api")
        viewModelScope.launch {
            _uiState.update { it.copy(isBusy = true, busyMessage = "Google Drive 동기화 중...") }
            val res = repo.syncGoogleDrive(token, s.gdriveFolderName.ifBlank { "Veridex" }, deviceName(), evictDevice)
            _uiState.update { it.copy(isBusy = false, busyMessage = null) }
            when (res) {
                is VeridexResult.Ok -> {
                    val (rep, folderId) = res.data
                    if (!folderId.isNullOrBlank() && folderId != s.gdriveFolderId) {
                        updateSyncSettings(s.copy(gdriveFolderId = folderId))
                    }
                    _uiState.update { it.copy(lastSyncSummary = rep.summaryKo) }
                    refreshSearch(immediate = true)
                    _uiState.value.selectedCard?.let { selectCard(it.id) }
                    toast(rep.summaryKo)
                }
                is VeridexResult.Err -> {
                    if (res.code == "DEVICE_LIMIT_REACHED") {
                        _uiState.update { it.copy(pendingDeviceLimit = repo.parseDeviceLimit(res.extra)) }
                    } else {
                        toast(res.message)
                    }
                }
            }
        }
    }

    fun resolveDeviceLimitEvictAndSync(victimName: String) {
        _uiState.update { it.copy(pendingDeviceLimit = null) }
        val ctx = pendingSync
        if (ctx != null && ctx.mode == "sqlite_file_db") {
            viewModelScope.launch {
                executeFileDbSync(ctx, ctx.password, victimName)
            }
        } else {
            triggerSyncNow(evictDevice = victimName)
        }
    }

    fun dismissDeviceLimitDialog() {
        _uiState.update { it.copy(pendingDeviceLimit = null) }
    }

    // ─── Export / Print / Clipboard / Backup ─────────────────────────────────

    fun copyCardSummary(cardId: String) {
        viewModelScope.launch {
            when (val r = repo.formatClipboardSummary(cardId)) {
                is VeridexResult.Ok -> {
                    AndroidCardActions.copyText(appCtx, "VERIDEX 명함", r.data)
                    toast("연락처 요약을 클립보드에 복사했습니다.")
                }
                is VeridexResult.Err -> toast(r.message)
            }
        }
    }

    fun shareExportVcard(cardIds: List<String>? = null) {
        viewModelScope.launch {
            val out = File(appCtx.cacheDir, "exports/veridex_contacts.vcf").apply { parentFile?.mkdirs() }
            when (val r = repo.exportVcard(out.absolutePath, cardIds)) {
                is VeridexResult.Ok -> {
                    AndroidCardActions.shareFile(appCtx, out, "text/vcard", "vCard 공유 (${r.data}건)")
                }
                is VeridexResult.Err -> toast(r.message)
            }
        }
    }

    fun shareExportCsv(cardIds: List<String>? = null) {
        viewModelScope.launch {
            val out = File(appCtx.cacheDir, "exports/veridex_cards.csv").apply { parentFile?.mkdirs() }
            when (val r = repo.exportCsv(out.absolutePath, cardIds)) {
                is VeridexResult.Ok -> {
                    AndroidCardActions.shareFile(appCtx, out, "text/csv", "CSV 공유 (${r.data}건)")
                }
                is VeridexResult.Err -> toast(r.message)
            }
        }
    }

    fun printCardA4(cardId: String, activityContext: android.content.Context) {
        viewModelScope.launch {
            when (val r = repo.renderPrintableHtml(cardId, autoPrint = false)) {
                is VeridexResult.Ok -> {
                    AndroidCardActions.printHtml(activityContext, "VERIDEX_$cardId", r.data)
                }
                is VeridexResult.Err -> toast(r.message)
            }
        }
    }

    fun shareBackupZip() {
        viewModelScope.launch {
            val out = File(appCtx.cacheDir, "exports/veridex_backup.zip").apply { parentFile?.mkdirs() }
            _uiState.update { it.copy(isBusy = true, busyMessage = "백업 ZIP 생성 중...") }
            val r = repo.exportBackupZip(out.absolutePath)
            _uiState.update { it.copy(isBusy = false, busyMessage = null) }
            when (r) {
                is VeridexResult.Ok -> {
                    AndroidCardActions.shareFile(appCtx, out, "application/zip", "VERIDEX 백업 ZIP (${r.data}장)")
                }
                is VeridexResult.Err -> toast(r.message)
            }
        }
    }

    fun restoreBackupZip(uri: Uri) {
        viewModelScope.launch {
            val staged = File(stagingDir, "restore_input.zip")
            if (!SafFileBridge.copyUriToFile(appCtx, uri, staged)) {
                toast("선택한 ZIP 파일을 읽을 수 없습니다.")
                return@launch
            }
            _uiState.update { it.copy(isBusy = true, busyMessage = "백업 ZIP 복원 중...") }
            val r = repo.restoreBackupZip(staged.absolutePath)
            _uiState.update { it.copy(isBusy = false, busyMessage = null) }
            when (r) {
                is VeridexResult.Ok -> {
                    refreshSearch(immediate = true)
                    toast(r.data)
                }
                is VeridexResult.Err -> toast(r.message)
            }
        }
    }

    fun handleIncomingShareUris(uris: List<Uri>) {
        if (uris.isEmpty()) return
        if (uris.size == 1 && !SafFileBridge.isPdf(appCtx, uris.first())) {
            viewModelScope.launch {
                val bytes = SafFileBridge.readNormalizedImagePng(appCtx, uris.first()) ?: return@launch
                setCapturedImage(isFront = true, bytes = bytes)
                _pendingNavRoute.tryEmit("edit/new")
            }
        } else {
            importBatchUris(uris)
            _pendingNavRoute.tryEmit("batch")
        }
    }
}
