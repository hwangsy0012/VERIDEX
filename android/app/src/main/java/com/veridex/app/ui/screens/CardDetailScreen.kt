package com.veridex.app.ui.screens

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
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
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.Call
import androidx.compose.material.icons.filled.ContentCopy
import androidx.compose.material.icons.filled.Crop
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.Edit
import androidx.compose.material.icons.filled.Email
import androidx.compose.material.icons.filled.ImageSearch
import androidx.compose.material.icons.filled.Language
import androidx.compose.material.icons.filled.Message
import androidx.compose.material.icons.filled.NoteAdd
import androidx.compose.material.icons.filled.PersonAdd
import androidx.compose.material.icons.filled.Print
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.AssistChip
import androidx.compose.material3.Button
import androidx.compose.material3.Checkbox
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Slider
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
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
import com.veridex.app.bridge.CardMemo
import com.veridex.app.bridge.VeridexHelpers
import com.veridex.app.platform.AndroidCardActions
import com.veridex.app.ui.components.CardLogoBadge
import com.veridex.app.ui.components.DeviceSyncBadgeRow
import com.veridex.app.ui.components.buildThemeGradientBrush
import com.veridex.app.ui.components.decodeBytesToImageBitmap
import com.veridex.app.ui.theme.VeridexDanger
import com.veridex.app.ui.theme.VeridexGold
import com.veridex.app.ui.theme.VeridexImportantBgDark
import com.veridex.app.ui.theme.VeridexImportantBgLight
import com.veridex.app.ui.theme.VeridexNavy
import com.veridex.app.ui.theme.parseHexColor
import com.veridex.app.viewmodel.VeridexUiState
import com.veridex.app.viewmodel.VeridexViewModel

@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
fun CardDetailScreen(
    cardId: String,
    state: VeridexUiState,
    vm: VeridexViewModel,
    onBack: () -> Unit,
    onEdit: (String) -> Unit,
    onOpenViewer: (String) -> Unit,
    onOpenCrop: (String) -> Unit,
) {
    val context = LocalContext.current
    LaunchedEffect(cardId) { vm.selectCard(cardId) }

    val card = state.selectedCard?.takeIf { it.id == cardId }
    var showForeign by remember(cardId) { mutableStateOf(false) }
    var onlyImportantMemos by remember { mutableStateOf(false) }
    var newMemoTag by remember { mutableStateOf("일반") }
    var newMemoText by remember { mutableStateOf("") }
    var newMemoImportant by remember { mutableStateOf(false) }
    var showTagDropdown by remember { mutableStateOf(false) }
    var editingMemo by remember { mutableStateOf<CardMemo?>(null) }

    var logoBytes by remember(cardId, state.assetVersion) { mutableStateOf<ByteArray?>(null) }
    var portraitBytes by remember(cardId, state.assetVersion) { mutableStateOf<ByteArray?>(null) }
    var frontBytes by remember(cardId, state.assetVersion) { mutableStateOf<ByteArray?>(null) }
    var backBytes by remember(cardId, state.assetVersion) { mutableStateOf<ByteArray?>(null) }

    LaunchedEffect(card?.id, card?.assets, state.assetVersion) {
        if (card != null) {
            logoBytes = if (card.assets.logo != null) vm.loadAssetBytes(card.id, "logo.png") else null
            portraitBytes = if (card.assets.portrait != null) vm.loadAssetBytes(card.id, "portrait.png") else null
            frontBytes = if (card.assets.originalFront != null) vm.loadAssetBytes(card.id, card.assets.originalFront) else null
            backBytes = if (card.assets.originalBack != null) vm.loadAssetBytes(card.id, "original_back.png") else null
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
                        Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = "뒤로")
                    }
                },
                title = {
                    Text(
                        card?.profile?.displayName() ?: "명함 상세",
                        fontWeight = FontWeight.Bold,
                    )
                },
                actions = {
                    if (card != null) {
                        IconButton(onClick = { vm.printCardA4(card.id, context) }) {
                            Icon(Icons.Filled.Print, contentDescription = "인쇄/PDF")
                        }
                        IconButton(onClick = { onEdit(card.id) }) {
                            Icon(Icons.Filled.Edit, contentDescription = "편집")
                        }
                    }
                },
            )
        },
    ) { padding ->
        if (card == null) {
            Box(
                modifier = Modifier.fillMaxSize().padding(padding),
                contentAlignment = Alignment.Center,
            ) {
                Text("명함 정보를 불러오는 중...")
            }
            return@Scaffold
        }

        val effectiveOverlay = VeridexHelpers.resolveEffectiveOverlayOpacity(
            cardOpacity = card.visualTheme.overlayOpacity,
            globalOverride = if (state.globalOverlayEnabled) state.globalOverlayOpacity else null,
        )
        val headerBrush = remember(card.visualTheme, effectiveOverlay) {
            buildThemeGradientBrush(card.visualTheme, effectiveOverlay)
        }
        val textOnHeader = remember(card.visualTheme.recommendedTextColor) {
            parseHexColor(card.visualTheme.recommendedTextColor, Color.White)
        }
        val fp = card.profile.foreignProfile
        val hasForeign = card.profile.hasForeignProfile()
        val displayMemos = card.activeMemos().filter { !onlyImportantMemos || it.isImportant }

        LazyColumn(
            modifier = Modifier
                .fillMaxSize()
                .padding(padding),
            contentPadding = PaddingValues(12.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            // 1. Clean GPU Gradient Executive Header (NO background.png)
            item {
                Surface(
                    shape = RoundedCornerShape(18.dp),
                    shadowElevation = 3.dp,
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Box(
                        modifier = Modifier
                            .fillMaxWidth()
                            .background(headerBrush)
                            .padding(18.dp),
                    ) {
                        Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.SpaceBetween,
                            ) {
                                Row(
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                                    modifier = Modifier.weight(1f),
                                ) {
                                    CardLogoBadge(
                                        logoBytes = logoBytes,
                                        initials = card.profile.companyInitials(),
                                        primaryColorHex = card.visualTheme.primaryColor,
                                        size = 48.dp,
                                    )
                                    Text(
                                        text = if (showForeign && !fp?.company.isNullOrBlank()) {
                                            fp!!.company
                                        } else {
                                            card.profile.displayCompany()
                                        },
                                        style = MaterialTheme.typography.titleMedium,
                                        fontWeight = FontWeight.Bold,
                                        color = textOnHeader,
                                    )
                                }
                                val portraitBmp = remember(portraitBytes) { decodeBytesToImageBitmap(portraitBytes) }
                                if (portraitBmp != null) {
                                    Image(
                                        bitmap = portraitBmp,
                                        contentDescription = "인물 사진",
                                        contentScale = ContentScale.Crop,
                                        modifier = Modifier
                                            .size(56.dp)
                                            .clip(CircleShape)
                                            .border(2.dp, Color.White.copy(alpha = 0.8f), CircleShape),
                                    )
                                }
                            }

                            Column(verticalArrangement = Arrangement.spacedBy(3.dp)) {
                                val shownName = if (showForeign && !fp?.name.isNullOrBlank()) {
                                    fp!!.name
                                } else {
                                    buildString {
                                        append(card.profile.displayName())
                                        if (card.profile.nameHanja.isNotBlank()) {
                                            append(" (${card.profile.nameHanja})")
                                        }
                                    }
                                }
                                Text(
                                    text = shownName,
                                    style = MaterialTheme.typography.headlineSmall,
                                    fontWeight = FontWeight.ExtraBold,
                                    color = textOnHeader,
                                )
                                val role = if (showForeign && fp != null) {
                                    listOf(fp.department, fp.title).filter { it.isNotBlank() }.joinToString(" / ")
                                } else {
                                    card.profile.roleSummary()
                                }
                                if (role.isNotBlank()) {
                                    Text(
                                        text = role,
                                        style = MaterialTheme.typography.bodyMedium,
                                        color = textOnHeader.copy(alpha = 0.9f),
                                    )
                                }
                                val creds = if (showForeign && fp != null) fp.credentials else card.profile.credentials
                                if (creds.isNotEmpty()) {
                                    Text(
                                        text = creds.joinToString(" · "),
                                        style = MaterialTheme.typography.labelMedium,
                                        color = textOnHeader.copy(alpha = 0.85f),
                                    )
                                }
                                val slogan = if (showForeign && fp != null) fp.slogan else card.profile.slogan
                                if (slogan.isNotBlank()) {
                                    Text(
                                        text = "“$slogan”",
                                        style = MaterialTheme.typography.bodySmall,
                                        color = textOnHeader.copy(alpha = 0.8f),
                                    )
                                }
                            }

                            if (hasForeign) {
                                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                    FilterChip(
                                        selected = !showForeign,
                                        onClick = { showForeign = false },
                                        label = { Text("한국어 신상") },
                                    )
                                    FilterChip(
                                        selected = showForeign,
                                        onClick = { showForeign = true },
                                        label = { Text("외국어 신상") },
                                    )
                                }
                            }
                        }
                    }
                }
            }

            // 2. Quick Actions + Overlay Opacity + Sync Device Badges
            item {
                Surface(
                    shape = RoundedCornerShape(14.dp),
                    color = MaterialTheme.colorScheme.surface,
                    tonalElevation = 1.dp,
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Column(
                        modifier = Modifier.padding(12.dp),
                        verticalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        FlowRow(
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                            verticalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            AssistChip(
                                onClick = { onOpenViewer(card.id) },
                                label = { Text("원본 비교") },
                                leadingIcon = { Icon(Icons.Filled.ImageSearch, null, Modifier.size(18.dp)) },
                            )
                            AssistChip(
                                onClick = { onOpenCrop(card.id) },
                                label = { Text("영역·테마") },
                                leadingIcon = { Icon(Icons.Filled.Crop, null, Modifier.size(18.dp)) },
                            )
                            AssistChip(
                                onClick = { AndroidCardActions.saveToContacts(context, card) },
                                label = { Text("연락처 저장") },
                                leadingIcon = { Icon(Icons.Filled.PersonAdd, null, Modifier.size(18.dp)) },
                            )
                            AssistChip(
                                onClick = { vm.copyCardSummary(card.id) },
                                label = { Text("요약 복사") },
                                leadingIcon = { Icon(Icons.Filled.ContentCopy, null, Modifier.size(18.dp)) },
                            )
                        }

                        // Device sync flags (max 5 slots: is_PC, is_S23Ultra, ...)
                        Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                            Text(
                                "동기화 디바이스 상태",
                                style = MaterialTheme.typography.labelSmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                            DeviceSyncBadgeRow(state.syncDevices, card.deviceSyncFlags)
                        }

                        // Compact overlay slider
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            modifier = Modifier.fillMaxWidth(),
                        ) {
                            Text(
                                "오버레이 ${(effectiveOverlay * 100).toInt()}%",
                                style = MaterialTheme.typography.labelSmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                modifier = Modifier.width(96.dp),
                            )
                            Slider(
                                value = effectiveOverlay,
                                onValueChange = {
                                    if (state.globalOverlayEnabled) {
                                        vm.setGlobalOverlayOpacity(it)
                                    } else {
                                        vm.updateCardOverlayOpacity(card, it)
                                    }
                                },
                                valueRange = 0f..VeridexHelpers.MAX_OVERLAY_OPACITY,
                                modifier = Modifier.weight(1f),
                            )
                            if (state.globalOverlayEnabled) {
                                Text(
                                    "전역",
                                    style = MaterialTheme.typography.labelSmall,
                                    color = VeridexGold,
                                    fontWeight = FontWeight.Bold,
                                )
                            }
                        }
                    }
                }
            }

            // 3. Expanded Profile Fields (13+ items) with tap actions + [+메모]
            item {
                Surface(
                    shape = RoundedCornerShape(14.dp),
                    color = MaterialTheme.colorScheme.surface,
                    tonalElevation = 1.dp,
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Column(
                        modifier = Modifier.padding(14.dp),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Text(
                            if (showForeign) "연락처 및 세부 정보 (외국어)" else "연락처 및 세부 정보",
                            style = MaterialTheme.typography.titleSmall,
                            fontWeight = FontWeight.Bold,
                        )
                        HorizontalDivider()

                        val mobiles = if (showForeign && fp != null) fp.mobiles else card.profile.mobiles
                        val directPhones = if (showForeign && fp != null) fp.directPhones else card.profile.directPhones
                        val phones = if (showForeign && fp != null) fp.phones else card.profile.phones
                        val faxes = if (showForeign && fp != null) fp.faxes else card.profile.faxes
                        val emails = if (showForeign && fp != null) fp.emails else card.profile.emails
                        val addresses = if (showForeign && fp != null) fp.addresses else card.profile.addresses
                        val websites = if (showForeign && fp != null) fp.websites else card.profile.websites
                        val sns = if (showForeign && fp != null) fp.snsLinks else card.profile.snsLinks
                        val postal = if (showForeign && fp != null) fp.postalCode else card.profile.postalCode
                        val secondary = if (showForeign && fp != null) fp.secondaryAffiliations else card.profile.secondaryAffiliations
                        val bizAreas = if (showForeign && fp != null) fp.businessAreas else card.profile.businessAreas
                        val career = if (showForeign && fp != null) fp.careerHistory else card.profile.careerHistory

                        mobiles.forEach { num ->
                            ContactActionRow("휴대전화", num, "연락처", onMemoTag = { newMemoTag = it }) {
                                IconButton(onClick = { AndroidCardActions.dial(context, num) }) {
                                    Icon(Icons.Filled.Call, "전화")
                                }
                                IconButton(onClick = { AndroidCardActions.sms(context, num) }) {
                                    Icon(Icons.Filled.Message, "문자")
                                }
                            }
                        }
                        directPhones.forEach { num ->
                            ContactActionRow("직통전화", num, "연락처", onMemoTag = { newMemoTag = it }) {
                                IconButton(onClick = { AndroidCardActions.dial(context, num) }) {
                                    Icon(Icons.Filled.Call, "전화")
                                }
                            }
                        }
                        phones.forEach { num ->
                            ContactActionRow("대표전화", num, "연락처", onMemoTag = { newMemoTag = it }) {
                                IconButton(onClick = { AndroidCardActions.dial(context, num) }) {
                                    Icon(Icons.Filled.Call, "전화")
                                }
                            }
                        }
                        faxes.forEach { num ->
                            ContactActionRow("팩스", num, "연락처", onMemoTag = { newMemoTag = it }) {
                                IconButton(onClick = { AndroidCardActions.copyText(context, "팩스", num) }) {
                                    Icon(Icons.Filled.ContentCopy, "복사")
                                }
                            }
                        }
                        emails.forEach { email ->
                            ContactActionRow("이메일", email, "이메일", onMemoTag = { newMemoTag = it }) {
                                IconButton(onClick = { AndroidCardActions.email(context, email) }) {
                                    Icon(Icons.Filled.Email, "이메일")
                                }
                            }
                        }
                        addresses.forEach { addr ->
                            val full = if (postal.isNotBlank() && !addr.contains(postal)) "($postal) $addr" else addr
                            ContactActionRow("주소", full, "주소", onMemoTag = { newMemoTag = it }) {
                                IconButton(onClick = { AndroidCardActions.copyText(context, "주소", full) }) {
                                    Icon(Icons.Filled.ContentCopy, "복사")
                                }
                            }
                        }
                        websites.forEach { url ->
                            ContactActionRow("웹사이트", url, "회사", onMemoTag = { newMemoTag = it }) {
                                IconButton(onClick = { AndroidCardActions.openUrl(context, url) }) {
                                    Icon(Icons.Filled.Language, "열기")
                                }
                            }
                        }
                        sns.forEach { link ->
                            ContactActionRow("SNS", link, "일반", onMemoTag = { newMemoTag = it }) {
                                IconButton(onClick = { AndroidCardActions.openUrl(context, link) }) {
                                    Icon(Icons.Filled.Language, "열기")
                                }
                            }
                        }
                        if (secondary.isNotEmpty()) {
                            SimpleInfoRow("겸직/부소속", secondary.joinToString("\n"))
                        }
                        if (bizAreas.isNotEmpty()) {
                            SimpleInfoRow("업무분야", bizAreas.joinToString(", "))
                        }
                        if (career.isNotEmpty()) {
                            SimpleInfoRow("주요경력", career.joinToString("\n"))
                        }
                        if (!showForeign && card.profile.certifications.isNotEmpty()) {
                            SimpleInfoRow("자격/인증", card.profile.certifications.joinToString(", "))
                        }
                        if (!showForeign && card.profile.extraFields.isNotEmpty()) {
                            card.profile.extraFields.forEach { extra ->
                                SimpleInfoRow(extra.label.ifBlank { "기타" }, extra.value)
                            }
                        }
                    }
                }
            }

            // 4. Large Original Front / Back Previews
            if (frontBytes != null || backBytes != null) {
                item {
                    Surface(
                        shape = RoundedCornerShape(14.dp),
                        color = MaterialTheme.colorScheme.surface,
                        tonalElevation = 1.dp,
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Column(
                            modifier = Modifier.padding(14.dp),
                            verticalArrangement = Arrangement.spacedBy(10.dp),
                        ) {
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.SpaceBetween,
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Text("원본 명함 이미지", style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.Bold)
                                TextButton(onClick = { onOpenViewer(card.id) }) {
                                    Text("크게 보기·회전")
                                }
                            }
                            decodeBytesToImageBitmap(frontBytes)?.let { bmp ->
                                Text("앞면", style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                                Image(
                                    bitmap = bmp,
                                    contentDescription = "명함 앞면 원본",
                                    contentScale = ContentScale.Fit,
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .aspectRatio(1.72f)
                                        .clip(RoundedCornerShape(10.dp))
                                        .background(Color(0xFFE2E8F0))
                                        .clickable { onOpenViewer(card.id) },
                                )
                            }
                            decodeBytesToImageBitmap(backBytes)?.let { bmp ->
                                Text("뒷면", style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                                Image(
                                    bitmap = bmp,
                                    contentDescription = "명함 뒷면 원본",
                                    contentScale = ContentScale.Fit,
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .aspectRatio(1.72f)
                                        .clip(RoundedCornerShape(10.dp))
                                        .background(Color(0xFFE2E8F0))
                                        .clickable { onOpenViewer(card.id) },
                                )
                            }
                        }
                    }
                }
            }

            // 5. Cumulative Memos (directly below profile & original preview, leading important checkbox -> Bold)
            item {
                Surface(
                    shape = RoundedCornerShape(14.dp),
                    color = MaterialTheme.colorScheme.surface,
                    tonalElevation = 1.dp,
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Column(
                        modifier = Modifier.padding(14.dp),
                        verticalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.SpaceBetween,
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Text(
                                "누적 메모 (${card.activeMemos().size})",
                                style = MaterialTheme.typography.titleSmall,
                                fontWeight = FontWeight.Bold,
                            )
                            FilterChip(
                                selected = onlyImportantMemos,
                                onClick = { onlyImportantMemos = !onlyImportantMemos },
                                label = { Text("중요 메모만 보기") },
                            )
                        }

                        // S-Pen friendly memo composer
                        Column(
                            modifier = Modifier
                                .fillMaxWidth()
                                .clip(RoundedCornerShape(10.dp))
                                .background(MaterialTheme.colorScheme.surfaceVariant.copy(alpha = 0.6f))
                                .padding(10.dp),
                            verticalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            Row(
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(6.dp),
                            ) {
                                Checkbox(
                                    checked = newMemoImportant,
                                    onCheckedChange = { newMemoImportant = it },
                                )
                                Text(
                                    "중요",
                                    fontWeight = if (newMemoImportant) FontWeight.Bold else FontWeight.Normal,
                                    color = if (newMemoImportant) VeridexGold else MaterialTheme.colorScheme.onSurface,
                                )
                                Spacer(Modifier.width(8.dp))
                                Box {
                                    OutlinedButton(onClick = { showTagDropdown = true }) {
                                        Text(newMemoTag)
                                    }
                                    DropdownMenu(expanded = showTagDropdown, onDismissRequest = { showTagDropdown = false }) {
                                        VeridexHelpers.MEMO_TAGS.forEach { t ->
                                            DropdownMenuItem(
                                                text = { Text(t) },
                                                onClick = { newMemoTag = t; showTagDropdown = false },
                                            )
                                        }
                                    }
                                }
                            }
                            OutlinedTextField(
                                value = newMemoText,
                                onValueChange = { newMemoText = it },
                                placeholder = { Text("미팅 내용, 소개 경위, 후속 일정 메모...") },
                                minLines = 2,
                                modifier = Modifier.fillMaxWidth(),
                            )
                            Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
                                Button(
                                    enabled = newMemoText.isNotBlank(),
                                    onClick = {
                                        vm.addMemo(card.id, newMemoTag, newMemoText, newMemoImportant)
                                        newMemoText = ""
                                        newMemoImportant = false
                                    },
                                ) {
                                    Text("메모 추가")
                                }
                            }
                        }
                    }
                }
            }

            if (displayMemos.isEmpty()) {
                item {
                    Box(
                        modifier = Modifier.fillMaxWidth().padding(vertical = 16.dp),
                        contentAlignment = Alignment.Center,
                    ) {
                        Text(
                            if (onlyImportantMemos) "중요 체크된 메모가 없습니다." else "첫 메모를 남겨 보세요.",
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            style = MaterialTheme.typography.bodySmall,
                        )
                    }
                }
            } else {
                items(displayMemos, key = { it.id }) { memo ->
                    val bg = if (memo.isImportant) {
                        if (state.isDarkTheme) VeridexImportantBgDark else VeridexImportantBgLight
                    } else {
                        MaterialTheme.colorScheme.surface
                    }
                    Surface(
                        shape = RoundedCornerShape(12.dp),
                        color = bg,
                        tonalElevation = 1.dp,
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Row(
                            modifier = Modifier.fillMaxWidth().padding(8.dp),
                            verticalAlignment = Alignment.Top,
                        ) {
                            if (memo.isImportant) {
                                Box(
                                    modifier = Modifier
                                        .width(4.dp)
                                        .height(48.dp)
                                        .background(VeridexGold, RoundedCornerShape(2.dp)),
                                )
                            }
                            Checkbox(
                                checked = memo.isImportant,
                                onCheckedChange = { checked ->
                                    vm.toggleMemoImportant(card.id, memo.id, checked)
                                },
                            )
                            Column(
                                modifier = Modifier.weight(1f).padding(top = 6.dp),
                                verticalArrangement = Arrangement.spacedBy(3.dp),
                            ) {
                                Text(
                                    text = memo.content,
                                    fontWeight = if (memo.isImportant) FontWeight.Bold else FontWeight.Normal,
                                    style = MaterialTheme.typography.bodyMedium,
                                )
                                Text(
                                    text = "${memo.tagLabelKo()} · ${memo.updatedAt.take(16).replace('T', ' ')}",
                                    style = MaterialTheme.typography.labelSmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                            }
                            IconButton(onClick = { editingMemo = memo }) {
                                Icon(Icons.Filled.Edit, "메모 수정", Modifier.size(18.dp))
                            }
                            IconButton(onClick = { vm.deleteMemo(card.id, memo.id) }) {
                                Icon(Icons.Filled.Delete, "메모 삭제", Modifier.size(18.dp), tint = VeridexDanger)
                            }
                        }
                    }
                }
            }

            item { Spacer(Modifier.height(24.dp)) }
        }
    }

    editingMemo?.let { memo ->
        var text by remember(memo) { mutableStateOf(memo.content) }
        var important by remember(memo) { mutableStateOf(memo.isImportant) }
        AlertDialog(
            onDismissRequest = { editingMemo = null },
            title = { Text("메모 수정", fontWeight = FontWeight.Bold) },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Checkbox(checked = important, onCheckedChange = { important = it })
                        Text("중요 메모 (진하게 표시)")
                    }
                    OutlinedTextField(
                        value = text,
                        onValueChange = { text = it },
                        minLines = 3,
                        modifier = Modifier.fillMaxWidth(),
                    )
                }
            },
            confirmButton = {
                Button(
                    enabled = text.isNotBlank(),
                    onClick = {
                        vm.updateMemo(cardId, memo.id, memo.tagLabelKo(), text, important)
                        editingMemo = null
                    },
                ) { Text("저장") }
            },
            dismissButton = {
                TextButton(onClick = { editingMemo = null }) { Text("취소") }
            },
        )
    }
}

@Composable
private fun ContactActionRow(
    label: String,
    value: String,
    memoTag: String,
    onMemoTag: (String) -> Unit,
    actions: @Composable () -> Unit,
) {
    Row(
        modifier = Modifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(modifier = Modifier.weight(1f)) {
            Text(label, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            Text(value, style = MaterialTheme.typography.bodyMedium, fontWeight = FontWeight.Medium)
        }
        actions()
        IconButton(onClick = { onMemoTag(memoTag) }) {
            Icon(Icons.Filled.NoteAdd, "메모 태그 선택", Modifier.size(18.dp))
        }
    }
}

@Composable
private fun SimpleInfoRow(label: String, value: String) {
    Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
        Text(label, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        Text(value, style = MaterialTheme.typography.bodyMedium)
    }
}
