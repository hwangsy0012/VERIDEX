package com.veridex.app.bridge

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.decodeFromJsonElement
import kotlinx.serialization.json.encodeToJsonElement
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put

sealed class VeridexResult<out T> {
    data class Ok<T>(val data: T) : VeridexResult<T>()
    data class Err(
        val code: String,
        val message: String,
        val extra: JsonElement? = null,
    ) : VeridexResult<Nothing>()
}

class VeridexRepository(dataDir: String) {
    val json = Json {
        ignoreUnknownKeys = true
        encodeDefaults = true
        isLenient = true
    }

    init {
        val raw = VeridexNative.nativeInit(dataDir)
        val obj = json.parseToJsonElement(raw).jsonObject
        check(obj["ok"]?.jsonPrimitive?.booleanOrNull == true) {
            "VERIDEX engine init failed: $raw"
        }
    }

    private suspend fun callRaw(action: String, payload: JsonObject = buildJsonObject {}): VeridexResult<JsonElement> =
        withContext(Dispatchers.IO) {
            val resRaw = VeridexNative.nativeCall(action, payload.toString())
            val obj = runCatching { json.parseToJsonElement(resRaw).jsonObject }
                .getOrElse {
                    return@withContext VeridexResult.Err("PARSE_ERROR", "응답 파싱 실패: ${it.message}")
                }
            if (obj["ok"]?.jsonPrimitive?.booleanOrNull == true) {
                VeridexResult.Ok(obj["data"] ?: JsonObject(emptyMap()))
            } else {
                VeridexResult.Err(
                    code = obj["error_code"]?.jsonPrimitive?.content ?: "UNKNOWN",
                    message = obj["message"]?.jsonPrimitive?.content ?: "오류가 발생했습니다.",
                    extra = obj["extra"],
                )
            }
        }

    suspend fun readAsset(cardId: String, filename: String): ByteArray? =
        withContext(Dispatchers.IO) {
            VeridexNative.nativeReadAsset(cardId, filename)?.takeIf { it.isNotEmpty() }
        }

    suspend fun saveAsset(cardId: String, filename: String, bytes: ByteArray): Boolean =
        withContext(Dispatchers.IO) {
            val raw = VeridexNative.nativeSaveAsset(cardId, filename, bytes)
            runCatching { json.parseToJsonElement(raw).jsonObject["ok"]?.jsonPrimitive?.booleanOrNull == true }
                .getOrDefault(false)
        }

    suspend fun searchCards(
        query: String = "",
        onlyImportant: Boolean = false,
        companyFilter: String? = null,
        memoTagFilter: String? = null,
        colorFamilyFilter: String? = null,
        sortOrder: String = "updated_desc",
    ): VeridexResult<List<SearchHitDto>> {
        val res = callRaw(
            "search_cards",
            buildJsonObject {
                put("query", query)
                put("only_with_important_memos", onlyImportant)
                companyFilter?.takeIf { it.isNotBlank() }?.let { put("company_filter", it) }
                memoTagFilter?.takeIf { it.isNotBlank() }?.let { put("memo_tag_filter", it) }
                colorFamilyFilter?.takeIf { it.isNotBlank() }?.let { put("color_family_filter", it) }
                put("sort_order", sortOrder)
            },
        )
        return when (res) {
            is VeridexResult.Ok -> VeridexResult.Ok(json.decodeFromJsonElement(res.data))
            is VeridexResult.Err -> res
        }
    }

    suspend fun getCard(id: String): VeridexResult<BusinessCard?> {
        val res = callRaw("get_card", buildJsonObject { put("id", id) })
        return when (res) {
            is VeridexResult.Ok -> VeridexResult.Ok(json.decodeFromJsonElement(res.data))
            is VeridexResult.Err -> res
        }
    }

    suspend fun upsertCard(
        card: BusinessCard,
        markDirty: Boolean = true,
        checkDuplicates: Boolean = false,
        frontPngB64: String? = null,
        backPngB64: String? = null,
        logoPngB64: String? = null,
        portraitPngB64: String? = null,
        removeLogo: Boolean = false,
        removePortrait: Boolean = false,
    ): VeridexResult<BusinessCard> {
        val res = callRaw(
            "upsert_card",
            buildJsonObject {
                put("card", json.encodeToJsonElement(card))
                put("mark_dirty", markDirty)
                put("check_duplicates", checkDuplicates)
                frontPngB64?.let { put("front_png_b64", it) }
                backPngB64?.let { put("back_png_b64", it) }
                logoPngB64?.let { put("logo_png_b64", it) }
                portraitPngB64?.let { put("portrait_png_b64", it) }
                put("remove_logo", removeLogo)
                put("remove_portrait", removePortrait)
            },
        )
        return when (res) {
            is VeridexResult.Ok -> VeridexResult.Ok(
                json.decodeFromJsonElement(res.data.jsonObject["card"]!!),
            )
            is VeridexResult.Err -> res
        }
    }

    suspend fun mergeDuplicate(
        existingCardId: String,
        incomingCard: BusinessCard,
        device: String,
    ): VeridexResult<BusinessCard> {
        val res = callRaw(
            "merge_duplicate",
            buildJsonObject {
                put("existing_card_id", existingCardId)
                put("incoming_card", json.encodeToJsonElement(incomingCard))
                put("device", device)
            },
        )
        return when (res) {
            is VeridexResult.Ok -> VeridexResult.Ok(
                json.decodeFromJsonElement(res.data.jsonObject["card"]!!),
            )
            is VeridexResult.Err -> res
        }
    }

    suspend fun softDeleteCard(id: String, device: String): VeridexResult<Unit> =
        when (val r = callRaw("soft_delete_card", buildJsonObject { put("id", id); put("device", device) })) {
            is VeridexResult.Ok -> VeridexResult.Ok(Unit)
            is VeridexResult.Err -> r
        }

    suspend fun listCompanies(): List<String> =
        when (val r = callRaw("list_companies")) {
            is VeridexResult.Ok -> json.decodeFromJsonElement(r.data)
            is VeridexResult.Err -> emptyList()
        }

    suspend fun getDirtyCount(): Int =
        when (val r = callRaw("get_dirty_count")) {
            is VeridexResult.Ok -> r.data.jsonObject["count"]?.jsonPrimitive?.intOrNull ?: 0
            is VeridexResult.Err -> 0
        }

    suspend fun addMemo(
        cardId: String,
        fieldTag: String,
        content: String,
        isImportant: Boolean,
        device: String,
    ): VeridexResult<CardMemo> {
        val res = callRaw(
            "add_memo",
            buildJsonObject {
                put("card_id", cardId)
                put("field_tag", fieldTag)
                put("content", content)
                put("is_important", isImportant)
                put("device", device)
            },
        )
        return when (res) {
            is VeridexResult.Ok -> VeridexResult.Ok(json.decodeFromJsonElement(res.data))
            is VeridexResult.Err -> res
        }
    }

    suspend fun updateMemo(
        cardId: String,
        memoId: String,
        fieldTag: String,
        content: String,
        isImportant: Boolean,
        device: String,
    ): VeridexResult<Unit> =
        when (
            val r = callRaw(
                "update_memo",
                buildJsonObject {
                    put("card_id", cardId)
                    put("memo_id", memoId)
                    put("field_tag", fieldTag)
                    put("content", content)
                    put("is_important", isImportant)
                    put("device", device)
                },
            )
        ) {
            is VeridexResult.Ok -> VeridexResult.Ok(Unit)
            is VeridexResult.Err -> r
        }

    suspend fun setMemoImportant(
        cardId: String,
        memoId: String,
        isImportant: Boolean,
        device: String,
    ): VeridexResult<Unit> =
        when (
            val r = callRaw(
                "set_memo_important",
                buildJsonObject {
                    put("card_id", cardId)
                    put("memo_id", memoId)
                    put("is_important", isImportant)
                    put("device", device)
                },
            )
        ) {
            is VeridexResult.Ok -> VeridexResult.Ok(Unit)
            is VeridexResult.Err -> r
        }

    suspend fun deleteMemo(cardId: String, memoId: String, device: String): VeridexResult<Unit> =
        when (
            val r = callRaw(
                "delete_memo",
                buildJsonObject {
                    put("card_id", cardId)
                    put("memo_id", memoId)
                    put("device", device)
                },
            )
        ) {
            is VeridexResult.Ok -> VeridexResult.Ok(Unit)
            is VeridexResult.Err -> r
        }

    suspend fun getAllSettings(): Map<String, String> =
        when (val r = callRaw("get_all_settings")) {
            is VeridexResult.Ok -> json.decodeFromJsonElement(r.data)
            is VeridexResult.Err -> emptyMap()
        }

    suspend fun setSetting(key: String, value: String) {
        callRaw("set_setting", buildJsonObject { put("key", key); put("value", value) })
    }

    suspend fun applyOverlayToAllCards(opacity: Float, device: String): VeridexResult<Int> =
        when (
            val r = callRaw(
                "apply_overlay_to_all_cards",
                buildJsonObject { put("opacity", opacity); put("device", device) },
            )
        ) {
            is VeridexResult.Ok -> VeridexResult.Ok(r.data.jsonObject["updated"]?.jsonPrimitive?.intOrNull ?: 0)
            is VeridexResult.Err -> r
        }

    suspend fun rotateImage(imageB64: String, turnsCw: Int): VeridexResult<String> =
        when (
            val r = callRaw(
                "rotate_image",
                buildJsonObject { put("image_b64", imageB64); put("turns_cw", turnsCw) },
            )
        ) {
            is VeridexResult.Ok -> VeridexResult.Ok(r.data.jsonObject["image_b64"]!!.jsonPrimitive.content)
            is VeridexResult.Err -> r
        }

    suspend fun autoRectifyImage(imageB64: String): VeridexResult<String> =
        when (val r = callRaw("auto_rectify_image", buildJsonObject { put("image_b64", imageB64) })) {
            is VeridexResult.Ok -> VeridexResult.Ok(r.data.jsonObject["image_b64"]!!.jsonPrimitive.content)
            is VeridexResult.Err -> r
        }

    suspend fun extractCardWithAi(
        imageB64: String,
        config: AiProviderConfig,
        apiKey: String?,
    ): VeridexResult<MobileExtractionDto> =
        when (
            val r = callRaw(
                "extract_card_with_ai",
                buildJsonObject {
                    put("image_b64", imageB64)
                    put("config", json.encodeToJsonElement(config))
                    apiKey?.takeIf { it.isNotBlank() }?.let { put("api_key", it) }
                },
            )
        ) {
            is VeridexResult.Ok -> VeridexResult.Ok(json.decodeFromJsonElement(r.data))
            is VeridexResult.Err -> r
        }

    suspend fun extractCardWithExternalOcr(
        imageB64: String,
        ocrLines: List<ExternalOcrLine>,
    ): VeridexResult<MobileExtractionDto> =
        when (
            val r = callRaw(
                "extract_card_with_external_ocr",
                buildJsonObject {
                    put("image_b64", imageB64)
                    put("ocr_lines", json.encodeToJsonElement(ocrLines))
                },
            )
        ) {
            is VeridexResult.Ok -> VeridexResult.Ok(json.decodeFromJsonElement(r.data))
            is VeridexResult.Err -> r
        }

    suspend fun detectSheetCardsLocal(imageB64: String, maxCards: Int = 12): VeridexResult<SheetLocalResultDto> =
        when (
            val r = callRaw(
                "detect_sheet_cards_local",
                buildJsonObject { put("image_b64", imageB64); put("max_cards", maxCards) },
            )
        ) {
            is VeridexResult.Ok -> VeridexResult.Ok(json.decodeFromJsonElement(r.data))
            is VeridexResult.Err -> r
        }

    suspend fun extractSheetCardsAi(
        imageB64: String,
        config: AiProviderConfig,
        apiKey: String,
        maxCards: Int = 12,
    ): VeridexResult<SheetAiResultDto> =
        when (
            val r = callRaw(
                "extract_sheet_cards_ai",
                buildJsonObject {
                    put("image_b64", imageB64)
                    put("config", json.encodeToJsonElement(config))
                    put("api_key", apiKey)
                    put("max_cards", maxCards)
                },
            )
        ) {
            is VeridexResult.Ok -> VeridexResult.Ok(json.decodeFromJsonElement(r.data))
            is VeridexResult.Err -> r
        }

    suspend fun cropAndReextractVisual(
        originalB64: String,
        logoBbox: List<Float>?,
        portraitBbox: List<Float>?,
        transparentLogo: Boolean,
        eyedropperHex: String? = null,
        backgroundType: String? = null,
    ): VeridexResult<CropVisualResultDto> =
        when (
            val r = callRaw(
                "crop_and_reextract_visual",
                buildJsonObject {
                    put("original_b64", originalB64)
                    logoBbox?.let { put("logo_bbox", json.encodeToJsonElement(it)) }
                    portraitBbox?.let { put("portrait_bbox", json.encodeToJsonElement(it)) }
                    put("transparent_logo", transparentLogo)
                    eyedropperHex?.let { put("eyedropper_hex", it) }
                    backgroundType?.let { put("background_type", it) }
                },
            )
        ) {
            is VeridexResult.Ok -> VeridexResult.Ok(json.decodeFromJsonElement(r.data))
            is VeridexResult.Err -> r
        }

    suspend fun testAiConnection(
        config: AiProviderConfig,
        apiKey: String?,
    ): VeridexResult<AiConnectionTestReport> =
        when (
            val r = callRaw(
                "test_ai_connection",
                buildJsonObject {
                    put("config", json.encodeToJsonElement(config))
                    apiKey?.let { put("api_key", it) }
                },
            )
        ) {
            is VeridexResult.Ok -> VeridexResult.Ok(json.decodeFromJsonElement(r.data))
            is VeridexResult.Err -> r
        }

    suspend fun exportCsv(outPath: String, cardIds: List<String>? = null): VeridexResult<Int> =
        when (
            val r = callRaw(
                "export_csv",
                buildJsonObject {
                    put("out_path", outPath)
                    cardIds?.let { ids ->
                        put("card_ids", buildJsonArray { ids.forEach { add(JsonPrimitive(it)) } })
                    }
                },
            )
        ) {
            is VeridexResult.Ok -> VeridexResult.Ok(r.data.jsonObject["count"]?.jsonPrimitive?.intOrNull ?: 0)
            is VeridexResult.Err -> r
        }

    suspend fun exportVcard(outPath: String, cardIds: List<String>? = null): VeridexResult<Int> =
        when (
            val r = callRaw(
                "export_vcard",
                buildJsonObject {
                    put("out_path", outPath)
                    cardIds?.let { ids ->
                        put("card_ids", buildJsonArray { ids.forEach { add(JsonPrimitive(it)) } })
                    }
                },
            )
        ) {
            is VeridexResult.Ok -> VeridexResult.Ok(r.data.jsonObject["count"]?.jsonPrimitive?.intOrNull ?: 0)
            is VeridexResult.Err -> r
        }

    suspend fun renderPrintableHtml(cardId: String, autoPrint: Boolean = false): VeridexResult<String> =
        when (
            val r = callRaw(
                "render_printable_html",
                buildJsonObject { put("card_id", cardId); put("auto_print", autoPrint) },
            )
        ) {
            is VeridexResult.Ok -> VeridexResult.Ok(r.data.jsonObject["html"]!!.jsonPrimitive.content)
            is VeridexResult.Err -> r
        }

    suspend fun exportBackupZip(outPath: String): VeridexResult<Int> =
        when (val r = callRaw("export_backup_zip", buildJsonObject { put("out_path", outPath) })) {
            is VeridexResult.Ok -> VeridexResult.Ok(r.data.jsonObject["count"]?.jsonPrimitive?.intOrNull ?: 0)
            is VeridexResult.Err -> r
        }

    suspend fun restoreBackupZip(zipPath: String): VeridexResult<String> =
        when (val r = callRaw("restore_backup_zip", buildJsonObject { put("zip_path", zipPath) })) {
            is VeridexResult.Ok -> VeridexResult.Ok(r.data.jsonObject["summary_ko"]?.jsonPrimitive?.content ?: "복원 완료")
            is VeridexResult.Err -> r
        }

    suspend fun formatClipboardSummary(cardId: String): VeridexResult<String> =
        when (val r = callRaw("format_clipboard_summary", buildJsonObject { put("card_id", cardId) })) {
            is VeridexResult.Ok -> VeridexResult.Ok(r.data.jsonObject["text"]!!.jsonPrimitive.content)
            is VeridexResult.Err -> r
        }

    suspend fun listSyncDevices(): List<SyncDeviceSlot> =
        when (val r = callRaw("list_sync_devices")) {
            is VeridexResult.Ok -> json.decodeFromJsonElement(r.data)
            is VeridexResult.Err -> emptyList()
        }

    suspend fun evictSyncDevice(deviceName: String): VeridexResult<List<SyncDeviceSlot>> =
        when (val r = callRaw("evict_sync_device", buildJsonObject { put("device_name", deviceName) })) {
            is VeridexResult.Ok -> VeridexResult.Ok(json.decodeFromJsonElement(r.data.jsonObject["devices"]!!))
            is VeridexResult.Err -> r
        }

    suspend fun inspectFileDb(path: String): String =
        when (val r = callRaw("inspect_file_db", buildJsonObject { put("path", path) })) {
            is VeridexResult.Ok -> r.data.jsonObject["status"]?.jsonPrimitive?.content ?: "invalid_format"
            is VeridexResult.Err -> "invalid_format"
        }

    suspend fun syncFileDb(
        filePath: String,
        password: String?,
        deviceName: String,
        evictDevice: String? = null,
    ): VeridexResult<SyncReportDto> =
        when (
            val r = callRaw(
                "sync_file_db",
                buildJsonObject {
                    put("file_path", filePath)
                    password?.takeIf { it.isNotBlank() }?.let { put("password", it) }
                    put("device_name", deviceName)
                    evictDevice?.takeIf { it.isNotBlank() }?.let { put("evict_device", it) }
                },
            )
        ) {
            is VeridexResult.Ok -> VeridexResult.Ok(json.decodeFromJsonElement(r.data))
            is VeridexResult.Err -> r
        }

    suspend fun changeFileDbPassword(
        filePath: String,
        currentPassword: String?,
        newPassword: String?,
    ): VeridexResult<Unit> =
        when (
            val r = callRaw(
                "change_file_db_password",
                buildJsonObject {
                    put("file_path", filePath)
                    currentPassword?.takeIf { it.isNotBlank() }?.let { put("current_password", it) }
                    newPassword?.takeIf { it.isNotBlank() }?.let { put("new_password", it) }
                },
            )
        ) {
            is VeridexResult.Ok -> VeridexResult.Ok(Unit)
            is VeridexResult.Err -> r
        }

    suspend fun syncFolder(
        folderPath: String,
        deviceName: String,
        evictDevice: String? = null,
    ): VeridexResult<SyncReportDto> =
        when (
            val r = callRaw(
                "sync_folder",
                buildJsonObject {
                    put("folder_path", folderPath)
                    put("device_name", deviceName)
                    evictDevice?.takeIf { it.isNotBlank() }?.let { put("evict_device", it) }
                },
            )
        ) {
            is VeridexResult.Ok -> VeridexResult.Ok(json.decodeFromJsonElement(r.data))
            is VeridexResult.Err -> r
        }

    suspend fun syncGoogleDrive(
        accessToken: String,
        folderPath: String,
        deviceName: String,
        evictDevice: String? = null,
    ): VeridexResult<Pair<SyncReportDto, String?>> =
        when (
            val r = callRaw(
                "sync_google_drive",
                buildJsonObject {
                    put("access_token", accessToken)
                    put("folder_path", folderPath)
                    put("device_name", deviceName)
                    evictDevice?.takeIf { it.isNotBlank() }?.let { put("evict_device", it) }
                },
            )
        ) {
            is VeridexResult.Ok -> {
                val rep: SyncReportDto = json.decodeFromJsonElement(r.data.jsonObject["report"]!!)
                val fid = r.data.jsonObject["folder_id"]?.jsonPrimitive?.content
                VeridexResult.Ok(rep to fid)
            }
            is VeridexResult.Err -> r
        }

    fun parseDeviceLimit(extra: JsonElement?): DeviceLimitPayload? {
        if (extra == null) return null
        return runCatching { json.decodeFromJsonElement<DeviceLimitPayload>(extra) }.getOrNull()
    }

    fun parseDuplicates(extra: JsonElement?): List<DuplicateMatchDto> {
        val matches = extra?.jsonObject?.get("matches") ?: return emptyList()
        return runCatching { json.decodeFromJsonElement<List<DuplicateMatchDto>>(matches) }.getOrDefault(emptyList())
    }
}
