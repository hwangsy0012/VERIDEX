package com.veridex.app.ui.screens

import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.AddPhotoAlternate
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.PictureAsPdf
import androidx.compose.material.icons.filled.RotateRight
import androidx.compose.material.icons.filled.Save
import androidx.compose.material3.Button
import androidx.compose.material3.Checkbox
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.veridex.app.ui.components.decodeBytesToImageBitmap
import com.veridex.app.ui.theme.VeridexDanger
import com.veridex.app.ui.theme.VeridexGold
import com.veridex.app.ui.theme.VeridexNavy
import com.veridex.app.viewmodel.BatchDraftItem
import com.veridex.app.viewmodel.VeridexUiState
import com.veridex.app.viewmodel.VeridexViewModel

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun BatchImportScreen(
    state: VeridexUiState,
    vm: VeridexViewModel,
    onBack: () -> Unit,
    onSavedAll: () -> Unit,
) {
    var pendingBackItemId by remember { mutableStateOf<String?>(null) }

    val multiImagePicker = rememberLauncherForActivityResult(
        ActivityResultContracts.OpenMultipleDocuments(),
    ) { uris: List<Uri> ->
        if (uris.isNotEmpty()) vm.importBatchUris(uris)
    }

    val pdfPicker = rememberLauncherForActivityResult(
        ActivityResultContracts.OpenMultipleDocuments(),
    ) { uris: List<Uri> ->
        if (uris.isNotEmpty()) vm.importBatchUris(uris)
    }

    val backAttachPicker = rememberLauncherForActivityResult(
        ActivityResultContracts.GetContent(),
    ) { uri: Uri? ->
        val id = pendingBackItemId
        pendingBackItemId = null
        if (uri != null && id != null) {
            vm.attachBackToBatchItem(id, uri)
        }
    }

    val selectedCount = state.batchItems.count { it.selected }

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
                title = { Text("일괄 스캔 · PDF (최대 12장/시트)", fontWeight = FontWeight.Bold) },
            )
        },
        bottomBar = {
            if (state.batchItems.isNotEmpty()) {
                Surface(shadowElevation = 6.dp, tonalElevation = 2.dp) {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 16.dp, vertical = 12.dp),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(
                            "선택 ${selectedCount} / ${state.batchItems.size}장",
                            fontWeight = FontWeight.SemiBold,
                        )
                        Button(
                            enabled = selectedCount > 0 && !state.isBatchProcessing,
                            onClick = { vm.saveSelectedBatchItems(onSavedAll) },
                        ) {
                            Icon(Icons.Filled.Save, null, Modifier.size(18.dp))
                            Spacer(Modifier.width(6.dp))
                            Text("선택 명함 전체 저장")
                        }
                    }
                }
            }
        },
    ) { padding ->
        Column(
            modifier = Modifier
                .fillMaxSize()
                .padding(padding)
                .padding(12.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Surface(
                shape = RoundedCornerShape(14.dp),
                color = MaterialTheme.colorScheme.surface,
                tonalElevation = 1.dp,
                modifier = Modifier.fillMaxWidth(),
            ) {
                Column(modifier = Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                        Button(
                            enabled = !state.isBatchProcessing,
                            onClick = { multiImagePicker.launch(arrayOf("image/*")) },
                            modifier = Modifier.weight(1f),
                        ) {
                            Icon(Icons.Filled.AddPhotoAlternate, null, Modifier.size(18.dp))
                            Spacer(Modifier.width(6.dp))
                            Text("이미지 선택")
                        }
                        OutlinedButton(
                            enabled = !state.isBatchProcessing,
                            onClick = { pdfPicker.launch(arrayOf("application/pdf")) },
                            modifier = Modifier.weight(1f),
                        ) {
                            Icon(Icons.Filled.PictureAsPdf, null, Modifier.size(18.dp))
                            Spacer(Modifier.width(6.dp))
                            Text("PDF 선택")
                        }
                    }

                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Column(modifier = Modifier.weight(1f)) {
                            Text(
                                "일괄 처리 정밀 모드 (AI 시트 정밀 분할·추출)",
                                style = MaterialTheme.typography.bodyMedium,
                                fontWeight = FontWeight.SemiBold,
                            )
                            Text(
                                if (state.hasAiApiKey) {
                                    "활성화 시 Gemini AI가 시트 전체(최대 12장)를 분할·회전·추출합니다."
                                } else {
                                    "API 키가 없어 로컬 12장 자동 분할 + 온디바이스 ML Kit OCR로 처리됩니다."
                                },
                                style = MaterialTheme.typography.labelSmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        Switch(
                            checked = state.batchPrecisionMode,
                            onCheckedChange = { vm.setBatchPrecisionMode(it) },
                        )
                    }
                }
            }

            if (state.isBatchProcessing) {
                Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    LinearProgressIndicator(modifier = Modifier.fillMaxWidth())
                    Text(
                        state.batchProgressText ?: "분석 중...",
                        style = MaterialTheme.typography.labelMedium,
                        color = MaterialTheme.colorScheme.primary,
                    )
                }
            }

            if (state.batchItems.isEmpty() && !state.isBatchProcessing) {
                Box(modifier = Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                    Text(
                        "스캔 이미지나 PDF를 선택하면 최대 12장/시트 단위로 자동 분할·추출됩니다.",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            } else {
                LazyColumn(
                    modifier = Modifier.fillMaxSize(),
                    contentPadding = PaddingValues(bottom = 16.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    items(state.batchItems, key = { it.id }) { item ->
                        BatchDraftCard(
                            item = item,
                            onToggle = { vm.toggleBatchItemSelected(item.id) },
                            onRotateReextract = { vm.rotateAndReextractBatchItem(item.id) },
                            onAttachBack = {
                                pendingBackItemId = item.id
                                backAttachPicker.launch("image/*")
                            },
                            onRemove = { vm.removeBatchItem(item.id) },
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun BatchDraftCard(
    item: BatchDraftItem,
    onToggle: () -> Unit,
    onRotateReextract: () -> Unit,
    onAttachBack: () -> Unit,
    onRemove: () -> Unit,
) {
    val thumb = remember(item.frontBytes) { decodeBytesToImageBitmap(item.frontBytes) }
    Surface(
        shape = RoundedCornerShape(12.dp),
        color = MaterialTheme.colorScheme.surface,
        tonalElevation = 1.dp,
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(modifier = Modifier.padding(10.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Checkbox(checked = item.selected, onCheckedChange = { onToggle() })
                if (thumb != null) {
                    Image(
                        bitmap = thumb,
                        contentDescription = item.label,
                        contentScale = ContentScale.Crop,
                        modifier = Modifier
                            .size(width = 96.dp, height = 56.dp)
                            .clip(RoundedCornerShape(6.dp))
                            .background(Color(0xFFE2E8F0)),
                    )
                }
                Spacer(Modifier.width(10.dp))
                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        item.card.profile.displayName(),
                        fontWeight = FontWeight.Bold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Text(
                        listOf(item.card.profile.displayCompany(), item.card.profile.roleSummary())
                            .filter { it.isNotBlank() }
                            .joinToString(" · "),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        Text(
                            if (item.usedAi) "AI 추출" else "ML Kit 로컬",
                            style = MaterialTheme.typography.labelSmall,
                            color = if (item.usedAi) VeridexGold else MaterialTheme.colorScheme.primary,
                            fontWeight = FontWeight.SemiBold,
                        )
                        if (item.backBytes != null) {
                            Text("뒷면 첨부됨", style = MaterialTheme.typography.labelSmall, color = Color(0xFF15803D))
                        }
                    }
                }
            }
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.End,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                TextButton(onClick = onRotateReextract) {
                    Icon(Icons.Filled.RotateRight, null, Modifier.size(16.dp))
                    Spacer(Modifier.width(4.dp))
                    Text("90° 회전·재추출")
                }
                TextButton(onClick = onAttachBack) {
                    Text(if (item.backBytes == null) "뒷면 추가" else "뒷면 교체")
                }
                IconButton(onClick = onRemove) {
                    Icon(Icons.Filled.Delete, "제거", tint = VeridexDanger, modifier = Modifier.size(18.dp))
                }
            }
            if (!item.notice.isNullOrBlank()) {
                Text(
                    item.notice,
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            Spacer(Modifier.height(2.dp))
        }
    }
}
