package com.veridex.app.ui.screens

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.AutoAwesomeMotion
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.ContentCopy
import androidx.compose.material.icons.filled.Crop
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.Edit
import androidx.compose.material.icons.filled.FilterList
import androidx.compose.material.icons.filled.ImageSearch
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.Print
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material.icons.filled.Share
import androidx.compose.material.icons.filled.Sync
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Badge
import androidx.compose.material3.BadgedBox
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExtendedFloatingActionButton
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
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
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.veridex.app.bridge.BusinessCard
import com.veridex.app.bridge.SearchHitDto
import com.veridex.app.bridge.VeridexHelpers
import com.veridex.app.ui.components.CardLogoBadge
import com.veridex.app.ui.components.ImportantMemoBadge
import com.veridex.app.ui.theme.VeridexDanger
import com.veridex.app.ui.theme.VeridexGold
import com.veridex.app.ui.theme.VeridexNavy
import com.veridex.app.ui.theme.parseHexColor
import com.veridex.app.viewmodel.VeridexUiState
import com.veridex.app.viewmodel.VeridexViewModel

@OptIn(ExperimentalMaterial3Api::class, ExperimentalFoundationApi::class)
@Composable
fun CardListScreen(
    state: VeridexUiState,
    vm: VeridexViewModel,
    onOpenDetail: (String) -> Unit,
    onNewCard: () -> Unit,
    onOpenEdit: (String) -> Unit,
    onOpenViewer: (String) -> Unit,
    onOpenCrop: (String) -> Unit,
    onOpenBatch: () -> Unit,
    onOpenSettings: () -> Unit,
) {
    val context = LocalContext.current
    val haptic = LocalHapticFeedback.current

    var actionMenuCard by remember { mutableStateOf<BusinessCard?>(null) }
    var deleteConfirmCard by remember { mutableStateOf<BusinessCard?>(null) }
    var showSortMenu by remember { mutableStateOf(false) }
    var showColorMenu by remember { mutableStateOf(false) }
    var showTagMenu by remember { mutableStateOf(false) }
    var showCompanyMenu by remember { mutableStateOf(false) }

    Scaffold(
        topBar = {
            TopAppBar(
                colors = TopAppBarDefaults.topAppBarColors(
                    containerColor = VeridexNavy,
                    titleContentColor = Color.White,
                    actionIconContentColor = Color.White,
                ),
                title = {
                    Column {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Text(
                                "VERIDEX",
                                fontWeight = FontWeight.ExtraBold,
                                style = MaterialTheme.typography.titleLarge,
                            )
                            Spacer(Modifier.width(6.dp))
                            Surface(
                                color = VeridexGold.copy(alpha = 0.25f),
                                shape = RoundedCornerShape(6.dp),
                            ) {
                                Text(
                                    "v1.2.7",
                                    color = Color(0xFFFDE68A),
                                    style = MaterialTheme.typography.labelSmall,
                                    modifier = Modifier.padding(horizontal = 6.dp, vertical = 2.dp),
                                )
                            }
                        }
                        Text(
                            "명함 ${state.hits.size}장 · 디바이스 ${state.syncSettings.deviceName.ifBlank { "S23Ultra" }}",
                            style = MaterialTheme.typography.labelSmall,
                            color = Color.White.copy(alpha = 0.78f),
                        )
                    }
                },
                actions = {
                    IconButton(onClick = { vm.triggerSyncNow() }) {
                        BadgedBox(
                            badge = {
                                if (state.dirtyCount > 0) {
                                    Badge { Text("${state.dirtyCount}") }
                                }
                            },
                        ) {
                            Icon(Icons.Filled.Sync, contentDescription = "동기화")
                        }
                    }
                    IconButton(onClick = onOpenBatch) {
                        Icon(Icons.Filled.AutoAwesomeMotion, contentDescription = "일괄 스캔/PDF")
                    }
                    IconButton(onClick = onOpenSettings) {
                        Icon(Icons.Filled.Settings, contentDescription = "설정")
                    }
                },
            )
        },
        floatingActionButton = {
            ExtendedFloatingActionButton(
                onClick = onNewCard,
                icon = { Icon(Icons.Filled.Add, contentDescription = null) },
                text = { Text("새 명함", fontWeight = FontWeight.SemiBold) },
                containerColor = VeridexNavy,
                contentColor = Color.White,
            )
        },
    ) { padding ->
        Column(
            modifier = Modifier
                .fillMaxSize()
                .padding(padding),
        ) {
            // Search box
            OutlinedTextField(
                value = state.query,
                onValueChange = { vm.onQueryChange(it) },
                placeholder = { Text("이름·회사·초성(ㅎㄱㄷ)·전화·메모 검색") },
                leadingIcon = { Icon(Icons.Filled.Search, contentDescription = null) },
                trailingIcon = {
                    if (state.query.isNotEmpty()) {
                        IconButton(onClick = { vm.onQueryChange("") }) {
                            Icon(Icons.Filled.Close, contentDescription = "검색어 지우기")
                        }
                    }
                },
                singleLine = true,
                shape = RoundedCornerShape(14.dp),
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 12.dp, vertical = 10.dp),
            )

            // Horizontal filter chips
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .horizontalScroll(rememberScrollState())
                    .padding(horizontal = 12.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                FilterChip(
                    selected = state.onlyImportant,
                    onClick = { vm.toggleOnlyImportant() },
                    label = { Text("★ 중요 메모") },
                )

                Box {
                    FilterChip(
                        selected = state.companyFilter.isNotBlank(),
                        onClick = { showCompanyMenu = true },
                        label = { Text(state.companyFilter.ifBlank { "회사 전체" }) },
                    )
                    DropdownMenu(expanded = showCompanyMenu, onDismissRequest = { showCompanyMenu = false }) {
                        DropdownMenuItem(
                            text = { Text("전체 회사") },
                            onClick = { vm.setCompanyFilter(""); showCompanyMenu = false },
                        )
                        state.companies.forEach { comp ->
                            DropdownMenuItem(
                                text = { Text(comp) },
                                onClick = { vm.setCompanyFilter(comp); showCompanyMenu = false },
                            )
                        }
                    }
                }

                Box {
                    FilterChip(
                        selected = state.memoTagFilter.isNotBlank(),
                        onClick = { showTagMenu = true },
                        label = { Text(state.memoTagFilter.ifBlank { "메모 태그" }) },
                    )
                    DropdownMenu(expanded = showTagMenu, onDismissRequest = { showTagMenu = false }) {
                        DropdownMenuItem(
                            text = { Text("전체 태그") },
                            onClick = { vm.setMemoTagFilter(""); showTagMenu = false },
                        )
                        VeridexHelpers.MEMO_TAGS.forEach { tag ->
                            DropdownMenuItem(
                                text = { Text(tag) },
                                onClick = { vm.setMemoTagFilter(tag); showTagMenu = false },
                            )
                        }
                    }
                }

                Box {
                    val colorLabel = VeridexHelpers.COLOR_FILTERS
                        .firstOrNull { it.first == state.colorFamilyFilter }?.second ?: "전체 색상"
                    FilterChip(
                        selected = state.colorFamilyFilter.isNotBlank(),
                        onClick = { showColorMenu = true },
                        label = { Text(colorLabel) },
                    )
                    DropdownMenu(expanded = showColorMenu, onDismissRequest = { showColorMenu = false }) {
                        VeridexHelpers.COLOR_FILTERS.forEach { (key, label) ->
                            DropdownMenuItem(
                                text = { Text(label) },
                                onClick = { vm.setColorFamilyFilter(key); showColorMenu = false },
                            )
                        }
                    }
                }

                Box {
                    val sortLabel = when (state.sortOrder) {
                        "name_asc" -> "이름순"
                        "company_asc" -> "회사순"
                        "created_desc" -> "등록순"
                        else -> "최근수정"
                    }
                    FilterChip(
                        selected = false,
                        onClick = { showSortMenu = true },
                        leadingIcon = { Icon(Icons.Filled.FilterList, contentDescription = null, modifier = Modifier.size(16.dp)) },
                        label = { Text(sortLabel) },
                    )
                    DropdownMenu(expanded = showSortMenu, onDismissRequest = { showSortMenu = false }) {
                        listOf(
                            "updated_desc" to "최근수정순",
                            "created_desc" to "등록순",
                            "name_asc" to "이름순",
                            "company_asc" to "회사순",
                        ).forEach { (k, label) ->
                            DropdownMenuItem(
                                text = { Text(label) },
                                onClick = { vm.setSortOrder(k); showSortMenu = false },
                            )
                        }
                    }
                }

                if (state.query.isNotBlank() || state.onlyImportant || state.companyFilter.isNotBlank() ||
                    state.memoTagFilter.isNotBlank() || state.colorFamilyFilter.isNotBlank()
                ) {
                    TextButton(onClick = { vm.resetFilters() }) {
                        Text("초기화")
                    }
                }
            }

            if (state.lastSyncSummary != null) {
                Surface(
                    color = MaterialTheme.colorScheme.primaryContainer.copy(alpha = 0.65f),
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 12.dp, vertical = 4.dp),
                    shape = RoundedCornerShape(8.dp),
                ) {
                    Text(
                        text = state.lastSyncSummary,
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.onPrimaryContainer,
                        modifier = Modifier.padding(horizontal = 10.dp, vertical = 5.dp),
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }

            Spacer(Modifier.height(4.dp))

            if (state.hits.isEmpty()) {
                Box(
                    modifier = Modifier.fillMaxSize(),
                    contentAlignment = Alignment.Center,
                ) {
                    Column(
                        horizontalAlignment = Alignment.CenterHorizontally,
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                        modifier = Modifier.padding(32.dp),
                    ) {
                        Text(
                            if (state.query.isBlank()) "등록된 명함이 없습니다" else "검색 결과가 없습니다",
                            style = MaterialTheme.typography.titleMedium,
                            fontWeight = FontWeight.SemiBold,
                        )
                        Text(
                            "오른쪽 아래 [+ 새 명함]으로 촬영하거나 상단 [일괄] 버튼으로 PDF/스캔본을 불러오세요.",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
            } else {
                LazyColumn(
                    modifier = Modifier.fillMaxSize(),
                    contentPadding = PaddingValues(start = 12.dp, end = 12.dp, top = 4.dp, bottom = 92.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    items(state.hits, key = { it.card.id }) { hit ->
                        CardListItemRow(
                            hit = hit,
                            assetVersion = state.assetVersion,
                            loadLogo = { vm.loadAssetBytes(hit.card.id, "logo.png") },
                            onClick = { onOpenDetail(hit.card.id) },
                            onLongClick = {
                                haptic.performHapticFeedback(HapticFeedbackType.LongPress)
                                actionMenuCard = hit.card
                            },
                            onMoreClick = { actionMenuCard = hit.card },
                        )
                    }
                }
            }
        }
    }

    // Long-press / More bottom-sheet menu (parity with PC right-click context menu)
    actionMenuCard?.let { card ->
        ModalBottomSheet(onDismissRequest = { actionMenuCard = null }) {
            Column(modifier = Modifier.padding(bottom = 24.dp)) {
                Text(
                    "${card.profile.displayName()} · ${card.profile.displayCompany()}",
                    style = MaterialTheme.typography.titleMedium,
                    fontWeight = FontWeight.Bold,
                    modifier = Modifier.padding(horizontal = 20.dp, vertical = 8.dp),
                )
                HorizontalDivider()
                SheetMenuItem(Icons.Filled.Edit, "명함 편집") {
                    actionMenuCard = null
                    onOpenEdit(card.id)
                }
                SheetMenuItem(Icons.Filled.ImageSearch, "원본 크게 보기") {
                    actionMenuCard = null
                    onOpenViewer(card.id)
                }
                SheetMenuItem(Icons.Filled.Crop, "로고·인물·테마 영역 보정") {
                    actionMenuCard = null
                    onOpenCrop(card.id)
                }
                SheetMenuItem(Icons.Filled.Refresh, "앞면 다시 추출") {
                    actionMenuCard = null
                    vm.reextractExistingCard(card.id, "front")
                }
                if (card.assets.originalBack != null) {
                    SheetMenuItem(Icons.Filled.Refresh, "뒷면(외국어) 다시 추출") {
                        actionMenuCard = null
                        vm.reextractExistingCard(card.id, "back")
                    }
                }
                SheetMenuItem(Icons.Filled.Share, "vCard(.vcf) 공유") {
                    actionMenuCard = null
                    vm.shareExportVcard(listOf(card.id))
                }
                SheetMenuItem(Icons.Filled.Share, "CSV 추출") {
                    actionMenuCard = null
                    vm.shareExportCsv(listOf(card.id))
                }
                SheetMenuItem(Icons.Filled.ContentCopy, "연락처 요약 복사") {
                    actionMenuCard = null
                    vm.copyCardSummary(card.id)
                }
                SheetMenuItem(Icons.Filled.Print, "인쇄 / PDF 저장 (A4)") {
                    actionMenuCard = null
                    vm.printCardA4(card.id, context)
                }
                HorizontalDivider(modifier = Modifier.padding(vertical = 4.dp))
                SheetMenuItem(Icons.Filled.Delete, "명함 삭제", tint = VeridexDanger) {
                    actionMenuCard = null
                    deleteConfirmCard = card
                }
            }
        }
    }

    deleteConfirmCard?.let { card ->
        AlertDialog(
            onDismissRequest = { deleteConfirmCard = null },
            title = { Text("명함 삭제", fontWeight = FontWeight.Bold) },
            text = { Text("'${card.profile.displayName()}' 명함을 삭제하시겠습니까?\n(동기화 시 다른 디바이스에도 삭제 상태가 반영됩니다.)") },
            confirmButton = {
                TextButton(
                    colors = ButtonDefaults.textButtonColors(contentColor = VeridexDanger),
                    onClick = {
                        vm.deleteCard(card.id)
                        deleteConfirmCard = null
                    },
                ) { Text("삭제") }
            },
            dismissButton = {
                TextButton(onClick = { deleteConfirmCard = null }) { Text("취소") }
            },
        )
    }
}

@Composable
private fun SheetMenuItem(
    icon: androidx.compose.ui.graphics.vector.ImageVector,
    label: String,
    tint: Color = MaterialTheme.colorScheme.onSurface,
    onClick: () -> Unit,
) {
    ListItem(
        headlineContent = { Text(label, color = tint, fontWeight = FontWeight.Medium) },
        leadingContent = { Icon(icon, contentDescription = null, tint = tint) },
        modifier = Modifier.clickable(onClick = onClick),
    )
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun CardListItemRow(
    hit: SearchHitDto,
    assetVersion: Int,
    loadLogo: suspend () -> ByteArray?,
    onClick: () -> Unit,
    onLongClick: () -> Unit,
    onMoreClick: () -> Unit,
) {
    val card = hit.card
    var logoBytes by remember(card.id, assetVersion) { mutableStateOf<ByteArray?>(null) }
    LaunchedEffect(card.id, card.assets.logo, assetVersion) {
        logoBytes = if (card.assets.logo != null) loadLogo() else null
    }
    val barColor = remember(card.visualTheme.primaryColor) {
        parseHexColor(card.visualTheme.primaryColor, VeridexNavy)
    }

    Surface(
        shape = RoundedCornerShape(14.dp),
        tonalElevation = 1.dp,
        shadowElevation = 1.dp,
        color = MaterialTheme.colorScheme.surface,
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(14.dp))
            .combinedClickable(onClick = onClick, onLongClick = onLongClick),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .height(82.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            // Left color accent bar
            Box(
                modifier = Modifier
                    .width(5.dp)
                    .fillMaxHeight()
                    .background(barColor),
            )
            Spacer(Modifier.width(12.dp))
            CardLogoBadge(
                logoBytes = logoBytes,
                initials = card.profile.companyInitials(),
                primaryColorHex = card.visualTheme.primaryColor,
                size = 46.dp,
            )
            Spacer(Modifier.width(12.dp))
            Column(
                modifier = Modifier.weight(1f),
                verticalArrangement = Arrangement.spacedBy(2.dp),
            ) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    Text(
                        text = card.profile.displayName(),
                        style = MaterialTheme.typography.titleMedium,
                        fontWeight = FontWeight.Bold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    ImportantMemoBadge(card.importantMemoCount())
                    if (card.profile.hasForeignProfile()) {
                        Surface(
                            color = MaterialTheme.colorScheme.primaryContainer,
                            shape = RoundedCornerShape(5.dp),
                        ) {
                            Text(
                                "한/영",
                                style = MaterialTheme.typography.labelSmall,
                                color = MaterialTheme.colorScheme.onPrimaryContainer,
                                modifier = Modifier.padding(horizontal = 5.dp, vertical = 1.dp),
                            )
                        }
                    }
                }
                Text(
                    text = listOf(card.profile.displayCompany(), card.profile.roleSummary())
                        .filter { it.isNotBlank() }
                        .joinToString(" · "),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    card.profile.primaryPhone()?.let { phone ->
                        Text(
                            text = phone,
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.primary,
                            maxLines = 1,
                        )
                    }
                    if (hit.matchedInMemo) {
                        Text(
                            text = "메모 일치",
                            style = MaterialTheme.typography.labelSmall,
                            color = VeridexGold,
                            fontWeight = FontWeight.SemiBold,
                        )
                    }
                }
            }
            IconButton(onClick = onMoreClick) {
                Icon(
                    Icons.Filled.MoreVert,
                    contentDescription = "작업 메뉴",
                    tint = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
    }
}
