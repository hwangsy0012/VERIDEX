package com.veridex.app.ui.screens

import android.net.Uri
import android.util.Base64
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.AutoFixHigh
import androidx.compose.material.icons.filled.CameraAlt
import androidx.compose.material.icons.filled.PhotoLibrary
import androidx.compose.material.icons.filled.PictureAsPdf
import androidx.compose.material.icons.filled.Save
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.Tab
import androidx.compose.material3.TabRow
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import com.veridex.app.bridge.BusinessCard
import com.veridex.app.bridge.ContactProfile
import com.veridex.app.bridge.ForeignProfile
import com.veridex.app.bridge.VisualTheme
import com.veridex.app.platform.PdfPageRenderer
import com.veridex.app.platform.SafFileBridge
import com.veridex.app.ui.components.decodeBytesToImageBitmap
import com.veridex.app.ui.theme.VeridexNavy
import com.veridex.app.viewmodel.PendingCardSave
import com.veridex.app.viewmodel.VeridexUiState
import com.veridex.app.viewmodel.VeridexViewModel
import kotlinx.coroutines.launch

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun CardEditScreen(
    cardId: String?, // null or "new" for creating new card
    state: VeridexUiState,
    vm: VeridexViewModel,
    onBack: () -> Unit,
    onOpenCamera: (isFront: Boolean) -> Unit,
    onSaved: (String) -> Unit,
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val isNew = cardId == null || cardId == "new"

    var existingCard by remember(cardId) { mutableStateOf<BusinessCard?>(null) }
    var activeTab by remember { mutableIntStateOf(0) } // 0=Korean, 1=Foreign

    var frontBytes by remember(cardId) { mutableStateOf<ByteArray?>(null) }
    var backBytes by remember(cardId) { mutableStateOf<ByteArray?>(null) }
    var extractedLogoBytes by remember(cardId) { mutableStateOf<ByteArray?>(null) }
    var extractedPortraitBytes by remember(cardId) { mutableStateOf<ByteArray?>(null) }
    var theme by remember(cardId) { mutableStateOf(VisualTheme()) }
    var extractNotice by remember { mutableStateOf<String?>(null) }

    // Korean fields
    var name by remember { mutableStateOf("") }
    var nameHanja by remember { mutableStateOf("") }
    var credentials by remember { mutableStateOf("") }
    var company by remember { mutableStateOf("") }
    var department by remember { mutableStateOf("") }
    var title by remember { mutableStateOf("") }
    var secondaryAff by remember { mutableStateOf("") }
    var mobiles by remember { mutableStateOf("") }
    var directPhones by remember { mutableStateOf("") }
    var phones by remember { mutableStateOf("") }
    var faxes by remember { mutableStateOf("") }
    var emails by remember { mutableStateOf("") }
    var postalCode by remember { mutableStateOf("") }
    var addresses by remember { mutableStateOf("") }
    var websites by remember { mutableStateOf("") }
    var snsLinks by remember { mutableStateOf("") }
    var businessAreas by remember { mutableStateOf("") }
    var careerHistory by remember { mutableStateOf("") }
    var certifications by remember { mutableStateOf("") }
    var slogan by remember { mutableStateOf("") }

    // Foreign fields
    var fName by remember { mutableStateOf("") }
    var fCredentials by remember { mutableStateOf("") }
    var fCompany by remember { mutableStateOf("") }
    var fDepartment by remember { mutableStateOf("") }
    var fTitle by remember { mutableStateOf("") }
    var fMobiles by remember { mutableStateOf("") }
    var fDirectPhones by remember { mutableStateOf("") }
    var fPhones by remember { mutableStateOf("") }
    var fFaxes by remember { mutableStateOf("") }
    var fEmails by remember { mutableStateOf("") }
    var fPostal by remember { mutableStateOf("") }
    var fAddresses by remember { mutableStateOf("") }
    var fWebsites by remember { mutableStateOf("") }
    var fSns by remember { mutableStateOf("") }
    var fSlogan by remember { mutableStateOf("") }

    fun applyKoreanProfile(p: ContactProfile) {
        name = p.name; nameHanja = p.nameHanja; credentials = p.credentials.joinToString(", ")
        company = p.company; department = p.department; title = p.title
        secondaryAff = p.secondaryAffiliations.joinToString("\n")
        mobiles = p.mobiles.joinToString("\n"); directPhones = p.directPhones.joinToString("\n")
        phones = p.phones.joinToString("\n"); faxes = p.faxes.joinToString("\n")
        emails = p.emails.joinToString("\n"); postalCode = p.postalCode
        addresses = p.addresses.joinToString("\n"); websites = p.websites.joinToString("\n")
        snsLinks = p.snsLinks.joinToString("\n"); businessAreas = p.businessAreas.joinToString(", ")
        careerHistory = p.careerHistory.joinToString("\n"); certifications = p.certifications.joinToString(", ")
        slogan = p.slogan
    }

    fun applyForeignProfile(fp: ForeignProfile?) {
        fp ?: return
        fName = fp.name; fCredentials = fp.credentials.joinToString(", ")
        fCompany = fp.company; fDepartment = fp.department; fTitle = fp.title
        fMobiles = fp.mobiles.joinToString("\n"); fDirectPhones = fp.directPhones.joinToString("\n")
        fPhones = fp.phones.joinToString("\n"); fFaxes = fp.faxes.joinToString("\n")
        fEmails = fp.emails.joinToString("\n"); fPostal = fp.postalCode
        fAddresses = fp.addresses.joinToString("\n"); fWebsites = fp.websites.joinToString("\n")
        fSns = fp.snsLinks.joinToString("\n"); fSlogan = fp.slogan
    }

    fun splitLines(s: String) = s.lines().map { it.trim() }.filter { it.isNotEmpty() }
    fun splitComma(s: String) = s.split(',', '\n').map { it.trim() }.filter { it.isNotEmpty() }

    LaunchedEffect(cardId) {
        if (!isNew && cardId != null) {
            vm.getCardSuspend(cardId)?.let { c ->
                existingCard = c
                theme = c.visualTheme
                applyKoreanProfile(c.profile)
                applyForeignProfile(c.profile.foreignProfile)
                frontBytes = vm.loadAssetBytes(c.id, c.assets.originalFront ?: "original.png")
                backBytes = vm.loadAssetBytes(c.id, "original_back.png")
            }
        }
    }

    fun runExtraction(bytes: ByteArray, isFront: Boolean) {
        scope.launch {
            extractNotice = if (isFront) "앞면 분석 중..." else "뒷면(외국어) 분석 중..."
            val ext = vm.extractCardSmart(bytes)
            if (ext != null) {
                val rectBytes = runCatching { Base64.decode(ext.rectifiedPngB64, Base64.DEFAULT) }.getOrNull() ?: bytes
                if (isFront) {
                    frontBytes = rectBytes
                    applyKoreanProfile(ext.profile)
                    theme = ext.visualTheme.copy(overlayOpacity = state.globalOverlayOpacity)
                    extractedLogoBytes = ext.logoPngB64?.let { runCatching { Base64.decode(it, Base64.DEFAULT) }.getOrNull() }
                    extractedPortraitBytes = ext.portraitPngB64?.let { runCatching { Base64.decode(it, Base64.DEFAULT) }.getOrNull() }
                } else {
                    backBytes = rectBytes
                    applyForeignProfile(
                        ForeignProfile(
                            name = ext.profile.name,
                            credentials = ext.profile.credentials,
                            company = ext.profile.company,
                            department = ext.profile.department,
                            title = ext.profile.title,
                            mobiles = ext.profile.mobiles,
                            phones = ext.profile.phones,
                            directPhones = ext.profile.directPhones,
                            faxes = ext.profile.faxes,
                            emails = ext.profile.emails,
                            postalCode = ext.profile.postalCode,
                            addresses = ext.profile.addresses,
                            websites = ext.profile.websites,
                            snsLinks = ext.profile.snsLinks,
                            slogan = ext.profile.slogan,
                            rawOcrText = ext.profile.rawOcrText,
                        ),
                    )
                    activeTab = 1
                }
                extractNotice = ext.fallbackNotice ?: if (ext.usedAi) "AI 정밀 추출 완료" else "로컬 OCR 추출 완료"
            } else {
                extractNotice = "추출 실패 — 직접 입력해 주세요."
            }
        }
    }

    // Consume freshly captured CameraX / share-intent images
    LaunchedEffect(state.capturedFrontBytes) {
        state.capturedFrontBytes?.let { bytes ->
            frontBytes = bytes
            if (state.autoExtractOnImport) runExtraction(bytes, isFront = true)
            vm.clearCapturedImages()
        }
    }
    LaunchedEffect(state.capturedBackBytes) {
        state.capturedBackBytes?.let { bytes ->
            backBytes = bytes
            if (state.autoExtractOnImport) runExtraction(bytes, isFront = false)
            vm.clearCapturedImages()
        }
    }

    val frontGalleryPicker = rememberLauncherForActivityResult(ActivityResultContracts.GetContent()) { uri: Uri? ->
        uri ?: return@rememberLauncherForActivityResult
        scope.launch {
            val bytes = SafFileBridge.readNormalizedImagePng(context, uri) ?: return@launch
            frontBytes = bytes
            if (state.autoExtractOnImport) runExtraction(bytes, isFront = true)
        }
    }

    val backGalleryPicker = rememberLauncherForActivityResult(ActivityResultContracts.GetContent()) { uri: Uri? ->
        uri ?: return@rememberLauncherForActivityResult
        scope.launch {
            val bytes = SafFileBridge.readNormalizedImagePng(context, uri) ?: return@launch
            backBytes = bytes
            if (state.autoExtractOnImport) runExtraction(bytes, isFront = false)
        }
    }

    val pdfPicker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri: Uri? ->
        uri ?: return@rememberLauncherForActivityResult
        scope.launch {
            val pages = PdfPageRenderer.renderUriPagesToPng(context, uri, maxPages = 2)
            pages.getOrNull(0)?.let { frontBytes = it; if (state.autoExtractOnImport) runExtraction(it, true) }
            pages.getOrNull(1)?.let { backBytes = it; if (state.autoExtractOnImport) runExtraction(it, false) }
        }
    }

    Scaffold(
        topBar = {
            TopAppBar(
                colors = TopAppBarDefaults.topAppBarColors(
                    containerColor = VeridexNavy,
                    titleContentColor = Color.White,
                    navigationIconContentColor = Color.White,
                    actionIconContentColor = Color.White,
                ),
                navigationIcon = {
                    IconButton(onClick = onBack) {
                        Icon(Icons.AutoMirrored.Filled.ArrowBack, "뒤로")
                    }
                },
                title = { Text(if (isNew) "새 명함 등록" else "명함 편집", fontWeight = FontWeight.Bold) },
                actions = {
                    IconButton(
                        onClick = {
                            val fp = ForeignProfile(
                                name = fName.trim(), credentials = splitComma(fCredentials),
                                company = fCompany.trim(), department = fDepartment.trim(), title = fTitle.trim(),
                                mobiles = splitLines(fMobiles), directPhones = splitLines(fDirectPhones),
                                phones = splitLines(fPhones), faxes = splitLines(fFaxes),
                                emails = splitLines(fEmails), postalCode = fPostal.trim(),
                                addresses = splitLines(fAddresses), websites = splitLines(fWebsites),
                                snsLinks = splitLines(fSns), slogan = fSlogan.trim(),
                            ).takeUnless { it.isEffectivelyEmpty() }

                            val profile = ContactProfile(
                                name = name.trim(), nameHanja = nameHanja.trim(),
                                credentials = splitComma(credentials), company = company.trim(),
                                department = department.trim(), title = title.trim(),
                                secondaryAffiliations = splitLines(secondaryAff),
                                mobiles = splitLines(mobiles), directPhones = splitLines(directPhones),
                                phones = splitLines(phones), faxes = splitLines(faxes),
                                emails = splitLines(emails), postalCode = postalCode.trim(),
                                addresses = splitLines(addresses), websites = splitLines(websites),
                                snsLinks = splitLines(snsLinks), businessAreas = splitComma(businessAreas),
                                careerHistory = splitLines(careerHistory), certifications = splitComma(certifications),
                                slogan = slogan.trim(),
                                extraFields = existingCard?.profile?.extraFields ?: emptyList(),
                                foreignProfile = fp,
                            )

                            val card = (existingCard ?: BusinessCard(visualTheme = theme)).copy(
                                profile = profile,
                                visualTheme = theme,
                            )

                            vm.saveCard(
                                PendingCardSave(
                                    card = card,
                                    frontBytes = frontBytes,
                                    backBytes = backBytes,
                                    logoBytes = extractedLogoBytes,
                                    portraitBytes = extractedPortraitBytes,
                                    removeLogo = false,
                                    removePortrait = false,
                                    isNew = isNew,
                                ),
                            ) { saved -> onSaved(saved.id) }
                        },
                    ) {
                        Icon(Icons.Filled.Save, "저장")
                    }
                },
            )
        },
    ) { padding ->
        LazyColumn(
            modifier = Modifier.fillMaxSize().padding(padding),
            contentPadding = PaddingValues(12.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            // Image capture & picker panel
            item {
                Surface(
                    shape = RoundedCornerShape(14.dp),
                    color = MaterialTheme.colorScheme.surface,
                    tonalElevation = 1.dp,
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Column(modifier = Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                        Text("명함 원본 (앞면 / 뒷면)", style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.Bold)
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                            Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                                decodeBytesToImageBitmap(frontBytes)?.let { bmp ->
                                    Image(
                                        bitmap = bmp,
                                        contentDescription = "앞면",
                                        contentScale = ContentScale.Fit,
                                        modifier = Modifier.fillMaxWidth().aspectRatio(1.7f).clip(RoundedCornerShape(8.dp)).background(Color(0xFFE2E8F0)),
                                    )
                                }
                                Button(onClick = { onOpenCamera(true) }, modifier = Modifier.fillMaxWidth()) {
                                    Icon(Icons.Filled.CameraAlt, null, Modifier.size(16.dp))
                                    Spacer(Modifier.width(4.dp))
                                    Text("앞면 촬영")
                                }
                                OutlinedButton(onClick = { frontGalleryPicker.launch("image/*") }, modifier = Modifier.fillMaxWidth()) {
                                    Icon(Icons.Filled.PhotoLibrary, null, Modifier.size(16.dp))
                                    Spacer(Modifier.width(4.dp))
                                    Text("앞면 갤러리")
                                }
                            }
                            Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                                decodeBytesToImageBitmap(backBytes)?.let { bmp ->
                                    Image(
                                        bitmap = bmp,
                                        contentDescription = "뒷면",
                                        contentScale = ContentScale.Fit,
                                        modifier = Modifier.fillMaxWidth().aspectRatio(1.7f).clip(RoundedCornerShape(8.dp)).background(Color(0xFFE2E8F0)),
                                    )
                                }
                                OutlinedButton(onClick = { onOpenCamera(false) }, modifier = Modifier.fillMaxWidth()) {
                                    Icon(Icons.Filled.CameraAlt, null, Modifier.size(16.dp))
                                    Spacer(Modifier.width(4.dp))
                                    Text("뒷면 촬영")
                                }
                                OutlinedButton(onClick = { backGalleryPicker.launch("image/*") }, modifier = Modifier.fillMaxWidth()) {
                                    Icon(Icons.Filled.PhotoLibrary, null, Modifier.size(16.dp))
                                    Spacer(Modifier.width(4.dp))
                                    Text("뒷면 갤러리")
                                }
                            }
                        }

                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                            OutlinedButton(
                                onClick = { pdfPicker.launch(arrayOf("application/pdf")) },
                                modifier = Modifier.weight(1f),
                            ) {
                                Icon(Icons.Filled.PictureAsPdf, null, Modifier.size(16.dp))
                                Spacer(Modifier.width(4.dp))
                                Text("PDF 불러오기")
                            }
                            if (frontBytes != null) {
                                OutlinedButton(
                                    onClick = { runExtraction(frontBytes!!, activeTab == 0) },
                                    modifier = Modifier.weight(1f),
                                ) {
                                    Icon(Icons.Filled.AutoFixHigh, null, Modifier.size(16.dp))
                                    Spacer(Modifier.width(4.dp))
                                    Text("자동 재추출")
                                }
                            }
                        }

                        if (!extractNotice.isNullOrBlank()) {
                            Text(
                                extractNotice!!,
                                style = MaterialTheme.typography.labelSmall,
                                color = MaterialTheme.colorScheme.primary,
                                fontWeight = FontWeight.Medium,
                            )
                        }
                    }
                }
            }

            // Korean / Foreign tabs
            item {
                TabRow(selectedTabIndex = activeTab) {
                    Tab(selected = activeTab == 0, onClick = { activeTab = 0 }, text = { Text("한국어 신상 (앞면)") })
                    Tab(selected = activeTab == 1, onClick = { activeTab = 1 }, text = { Text("외국어 신상 (뒷면)") })
                }
            }

            if (activeTab == 0) {
                item {
                    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        EditField("이름", name) { name = it }
                        EditField("한자 성명", nameHanja) { nameHanja = it }
                        EditField("자격/호칭 (쉼표 구분)", credentials) { credentials = it }
                        EditField("회사/기관명", company) { company = it }
                        EditField("부서", department) { department = it }
                        EditField("직책", title) { title = it }
                        EditField("겸직/부소속 (줄바꿈 구분)", secondaryAff, multiline = true) { secondaryAff = it }
                        EditField("휴대전화 (줄바꿈 구분)", mobiles, multiline = true) { mobiles = it }
                        EditField("직통전화", directPhones, multiline = true) { directPhones = it }
                        EditField("대표전화", phones, multiline = true) { phones = it }
                        EditField("팩스", faxes, multiline = true) { faxes = it }
                        EditField("이메일", emails, multiline = true) { emails = it }
                        EditField("우편번호", postalCode) { postalCode = it }
                        EditField("주소", addresses, multiline = true) { addresses = it }
                        EditField("웹사이트", websites, multiline = true) { websites = it }
                        EditField("SNS 링크", snsLinks, multiline = true) { snsLinks = it }
                        EditField("업무분야 (쉼표 구분)", businessAreas) { businessAreas = it }
                        EditField("주요경력 (줄바꿈 구분)", careerHistory, multiline = true) { careerHistory = it }
                        EditField("자격/인증 (쉼표 구분)", certifications) { certifications = it }
                        EditField("슬로건/표어", slogan) { slogan = it }
                    }
                }
            } else {
                item {
                    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        EditField("Name (Foreign)", fName) { fName = it }
                        EditField("Credentials", fCredentials) { fCredentials = it }
                        EditField("Company / Organization", fCompany) { fCompany = it }
                        EditField("Department", fDepartment) { fDepartment = it }
                        EditField("Title", fTitle) { fTitle = it }
                        EditField("Mobile", fMobiles, multiline = true) { fMobiles = it }
                        EditField("Direct Phone", fDirectPhones, multiline = true) { fDirectPhones = it }
                        EditField("Office Phone", fPhones, multiline = true) { fPhones = it }
                        EditField("Fax", fFaxes, multiline = true) { fFaxes = it }
                        EditField("Email", fEmails, multiline = true) { fEmails = it }
                        EditField("Postal Code", fPostal) { fPostal = it }
                        EditField("Address", fAddresses, multiline = true) { fAddresses = it }
                        EditField("Website", fWebsites, multiline = true) { fWebsites = it }
                        EditField("SNS", fSns, multiline = true) { fSns = it }
                        EditField("Slogan", fSlogan) { fSlogan = it }
                    }
                }
            }

            item { Spacer(Modifier.height(36.dp)) }
        }
    }
}

@Composable
private fun EditField(
    label: String,
    value: String,
    multiline: Boolean = false,
    onValueChange: (String) -> Unit,
) {
    OutlinedTextField(
        value = value,
        onValueChange = onValueChange,
        label = { Text(label) },
        singleLine = !multiline,
        minLines = if (multiline) 2 else 1,
        modifier = Modifier.fillMaxWidth(),
    )
}
