package com.veridex.app.ui.screens

import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.CheckCircle
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.Error
import androidx.compose.material.icons.filled.FolderOpen
import androidx.compose.material.icons.filled.Key
import androidx.compose.material.icons.filled.NetworkCheck
import androidx.compose.material.icons.filled.Sync
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Slider
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Tab
import androidx.compose.material3.TabRow
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import com.veridex.app.bridge.VeridexHelpers
import com.veridex.app.ui.theme.VeridexDanger
import com.veridex.app.ui.theme.VeridexGold
import com.veridex.app.ui.theme.VeridexNavy
import com.veridex.app.ui.theme.VeridexSuccess
import com.veridex.app.viewmodel.VeridexUiState
import com.veridex.app.viewmodel.VeridexViewModel

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SettingsScreen(
    state: VeridexUiState,
    vm: VeridexViewModel,
    onBack: () -> Unit,
) {
    var tab by remember { mutableIntStateOf(0) }

    Scaffold(
        topBar = {
            TopAppBar(
                colors = TopAppBarDefaults.topAppBarColors(
                    containerColor = VeridexNavy,
                    titleContentColor = Color.White,
                    navigationIconContentColor = Color.White,
                ),
                navigationIcon = {
                    IconButton(onClick = onBack) {
                        Icon(Icons.AutoMirrored.Filled.ArrowBack, "뒤로")
                    }
                },
                title = { Text("설정 및 동기화", fontWeight = FontWeight.Bold) },
            )
        },
    ) { padding ->
        Column(modifier = Modifier.fillMaxSize().padding(padding)) {
            TabRow(selectedTabIndex = tab) {
                Tab(selected = tab == 0, onClick = { tab = 0 }, text = { Text("추출 / AI") })
                Tab(selected = tab == 1, onClick = { tab = 1 }, text = { Text("저장 / 동기화") })
                Tab(selected = tab == 2, onClick = { tab = 2 }, text = { Text("테마 · 관리") })
            }

            Column(
                modifier = Modifier
                    .fillMaxSize()
                    .verticalScroll(rememberScrollState())
                    .padding(14.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                when (tab) {
                    0 -> AiSettingsTab(state, vm)
                    1 -> SyncSettingsTab(state, vm)
                    else -> ThemeManageTab(state, vm)
                }
                Spacer(Modifier.height(24.dp))
            }
        }
    }
}

@Composable
private fun AiSettingsTab(state: VeridexUiState, vm: VeridexViewModel) {
    var model by remember(state.aiConfig) { mutableStateOf(state.aiConfig.model) }
    var endpoint by remember(state.aiConfig) { mutableStateOf(state.aiConfig.endpoint) }
    var mode by remember(state.aiConfig) { mutableStateOf(state.aiConfig.mode) }
    var apiKeyInput by remember { mutableStateOf("") }

    Surface(shape = RoundedCornerShape(14.dp), tonalElevation = 1.dp, modifier = Modifier.fillMaxWidth()) {
        Column(modifier = Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Text("OCR / AI 추출 엔진", style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.Bold)
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                FilterChip(
                    selected = mode == "ai_with_local_fallback",
                    onClick = { mode = "ai_with_local_fallback" },
                    label = { Text("AI + ML Kit 폴백") },
                )
                FilterChip(
                    selected = mode == "local_only",
                    onClick = { mode = "local_only" },
                    label = { Text("온디바이스 전용") },
                )
            }
            OutlinedTextField(
                value = model,
                onValueChange = { model = it },
                label = { Text("AI 모델명 (기본: gemini-helium)") },
                singleLine = true,
                modifier = Modifier.fillMaxWidth(),
            )
            OutlinedTextField(
                value = endpoint,
                onValueChange = { endpoint = it },
                label = { Text("API 엔드포인트") },
                singleLine = true,
                modifier = Modifier.fillMaxWidth(),
            )
            OutlinedTextField(
                value = apiKeyInput,
                onValueChange = { apiKeyInput = it },
                label = { Text(if (state.hasAiApiKey) "새 API 키 입력 (기존 키 Keystore 보관 중)" else "Google AI Studio API 키") },
                singleLine = true,
                visualTransformation = PasswordVisualTransformation(),
                leadingIcon = { Icon(Icons.Filled.Key, null) },
                modifier = Modifier.fillMaxWidth(),
            )
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                Button(
                    onClick = {
                        vm.saveAiSettings(
                            state.aiConfig.copy(mode = mode, model = model.trim(), endpoint = endpoint.trim()),
                            apiKeyInput.takeIf { it.isNotBlank() },
                        )
                        apiKeyInput = ""
                    },
                    modifier = Modifier.weight(1f),
                ) { Text("설정 저장") }
                if (state.hasAiApiKey) {
                    OutlinedButton(onClick = { vm.clearAiApiKey() }) { Text("키 삭제") }
                }
            }
        }
    }

    // External AI connection check button (parity with PC v1.2.5+)
    Surface(shape = RoundedCornerShape(14.dp), tonalElevation = 1.dp, modifier = Modifier.fillMaxWidth()) {
        Column(modifier = Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text("외부 AI 연결 진단", style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.Bold)
                Button(
                    enabled = !state.isTestingAi,
                    onClick = { vm.testAiConnection() },
                ) {
                    if (state.isTestingAi) {
                        CircularProgressIndicator(modifier = Modifier.size(16.dp), strokeWidth = 2.dp, color = Color.White)
                    } else {
                        Icon(Icons.Filled.NetworkCheck, null, Modifier.size(18.dp))
                    }
                    Spacer(Modifier.width(6.dp))
                    Text("외부 AI 연결 확인")
                }
            }
            state.aiTestReport?.let { rep ->
                val tint = if (rep.ok) VeridexSuccess else VeridexDanger
                Surface(
                    color = tint.copy(alpha = 0.1f),
                    shape = RoundedCornerShape(10.dp),
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Column(modifier = Modifier.padding(10.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                            Icon(if (rep.ok) Icons.Filled.CheckCircle else Icons.Filled.Error, null, tint = tint, modifier = Modifier.size(18.dp))
                            Text(rep.summaryKo, color = tint, fontWeight = FontWeight.Bold)
                        }
                        if (rep.detailKo.isNotBlank()) {
                            Text(rep.detailKo, style = MaterialTheme.typography.bodySmall)
                        }
                        Text(
                            "모델: ${rep.model} · ${rep.latencyMs} ms${rep.statusCode?.let { " · HTTP $it" } ?: ""}",
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
            }
        }
    }

    Surface(shape = RoundedCornerShape(14.dp), tonalElevation = 1.dp, modifier = Modifier.fillMaxWidth()) {
        Column(modifier = Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text("사진 등록 시 자동 OCR 추출")
                Switch(checked = state.autoExtractOnImport, onCheckedChange = { vm.setAutoExtractOnImport(it) })
            }
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text("일괄 처리 정밀 모드 (AI 시트 분할)")
                Switch(checked = state.batchPrecisionMode, onCheckedChange = { vm.setBatchPrecisionMode(it) })
            }
        }
    }
}

@Composable
private fun SyncSettingsTab(state: VeridexUiState, vm: VeridexViewModel) {
    var deviceName by remember(state.syncSettings.deviceName) { mutableStateOf(state.syncSettings.deviceName) }
    var gdriveFolder by remember(state.syncSettings.gdriveFolderName) { mutableStateOf(state.syncSettings.gdriveFolderName) }
    var gdriveTokenInput by remember { mutableStateOf("") }

    val openDbPicker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri: Uri? ->
        uri ?: return@rememberLauncherForActivityResult
        vm.attachSafFileDb(uri)
    }
    val createDbPicker = rememberLauncherForActivityResult(
        ActivityResultContracts.CreateDocument("application/octet-stream"),
    ) { uri: Uri? ->
        uri ?: return@rememberLauncherForActivityResult
        vm.attachSafFileDb(uri)
    }

    // Local-first banner
    Surface(
        color = VeridexSuccess.copy(alpha = 0.1f),
        shape = RoundedCornerShape(12.dp),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Text(
            "안정성 보장(로컬 우선 저장): Google Drive나 경량 파일 DB 동기화를 설정해도 모든 명함은 기기 내부 DB에 먼저 안전하게 저장됩니다. 상단 [동기화] 버튼을 누를 때만 원격과 병합합니다.",
            style = MaterialTheme.typography.bodySmall,
            color = VeridexSuccess,
            modifier = Modifier.padding(12.dp),
        )
    }

    // Sync mode selector
    Surface(shape = RoundedCornerShape(14.dp), tonalElevation = 1.dp, modifier = Modifier.fillMaxWidth()) {
        Column(modifier = Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text("동기화 저장 방식", style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.Bold)
            listOf(
                "disabled" to "로컬 전용 (동기화 사용 안 함)",
                "sqlite_file_db" to "경량 파일 DB (.vdxdb / .sqlite 암호화 권장)",
                "local_folder" to "기기 동기화 폴더 (card.json / index.json)",
                "google_drive_api" to "Google Drive API 직접 동기화",
            ).forEach { (key, label) ->
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    RadioButton(
                        selected = state.syncSettings.mode == key,
                        onClick = { vm.updateSyncSettings(state.syncSettings.copy(mode = key)) },
                    )
                    Text(label, style = MaterialTheme.typography.bodyMedium)
                }
            }

            if (state.syncSettings.mode == "sqlite_file_db") {
                HorizontalDivider(modifier = Modifier.padding(vertical = 4.dp))
                Text(
                    "연결된 파일: ${state.syncSettings.sqliteFilePath.ifBlank { "(미선택)" }}",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                    OutlinedButton(
                        onClick = { openDbPicker.launch(arrayOf("*/*")) },
                        modifier = Modifier.weight(1f),
                    ) {
                        Icon(Icons.Filled.FolderOpen, null, Modifier.size(16.dp))
                        Spacer(Modifier.width(4.dp))
                        Text("기존 DB 선택")
                    }
                    OutlinedButton(
                        onClick = { createDbPicker.launch("veridex.vdxdb") },
                        modifier = Modifier.weight(1f),
                    ) {
                        Text("새 .vdxdb 생성")
                    }
                }
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                    OutlinedButton(
                        onClick = { vm.requestChangeFileDbPassword() },
                        modifier = Modifier.weight(1f),
                    ) { Text("암호 변경") }
                    OutlinedButton(
                        enabled = state.hasCachedFileDbPassword,
                        onClick = { vm.clearCachedFileDbPassword() },
                        modifier = Modifier.weight(1f),
                    ) { Text("저장된 암호 삭제") }
                }
            }

            if (state.syncSettings.mode == "google_drive_api") {
                HorizontalDivider(modifier = Modifier.padding(vertical = 4.dp))
                OutlinedTextField(
                    value = gdriveFolder,
                    onValueChange = { gdriveFolder = it },
                    label = { Text("Google Drive 폴더 이름 (예: Veridex)") },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
                OutlinedTextField(
                    value = gdriveTokenInput,
                    onValueChange = { gdriveTokenInput = it },
                    label = { Text(if (state.hasGdriveToken) "새 Access Token (기존 토큰 Keystore 보관 중)" else "OAuth Access Token") },
                    singleLine = true,
                    visualTransformation = PasswordVisualTransformation(),
                    modifier = Modifier.fillMaxWidth(),
                )
                Button(
                    onClick = {
                        vm.updateSyncSettings(
                            state.syncSettings.copy(gdriveFolderName = gdriveFolder.trim().ifBlank { "Veridex" }),
                            gdriveTokenInput.takeIf { it.isNotBlank() },
                        )
                        gdriveTokenInput = ""
                    },
                ) { Text("Drive 설정 저장") }
            }

            Spacer(Modifier.height(4.dp))
            Button(
                onClick = { vm.triggerSyncNow() },
                modifier = Modifier.fillMaxWidth(),
            ) {
                Icon(Icons.Filled.Sync, null, Modifier.size(18.dp))
                Spacer(Modifier.width(6.dp))
                Text("지금 동기화 실행")
            }
        }
    }

    // Device identity & max-5 slots
    Surface(shape = RoundedCornerShape(14.dp), tonalElevation = 1.dp, modifier = Modifier.fillMaxWidth()) {
        Column(modifier = Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text(
                "동기화 디바이스 관리 (${state.syncDevices.size} / 5)",
                style = MaterialTheme.typography.titleSmall,
                fontWeight = FontWeight.Bold,
            )
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                OutlinedTextField(
                    value = deviceName,
                    onValueChange = { deviceName = it },
                    label = { Text("이 디바이스 이름") },
                    singleLine = true,
                    modifier = Modifier.weight(1f),
                )
                Button(
                    onClick = {
                        vm.updateSyncSettings(
                            state.syncSettings.copy(deviceName = deviceName.trim().ifBlank { "S23Ultra" }),
                        )
                    },
                ) { Text("적용") }
            }
            Text(
                "생성되는 열 이름: ${VeridexHelpers.deviceColumnName(deviceName)} (6번째 디바이스 접속 시 교체 대상 선택 창 표시)",
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            state.syncDevices.forEach { slot ->
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Column {
                        Text("${slot.name} (${slot.columnName})", fontWeight = FontWeight.Medium)
                        Text(
                            "최근: ${slot.lastSyncedAt.take(16).replace('T', ' ')}",
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    IconButton(onClick = { vm.evictDeviceFromSettings(slot.name) }) {
                        Icon(Icons.Filled.Delete, "제거", tint = VeridexDanger)
                    }
                }
            }
        }
    }
}

@Composable
private fun ThemeManageTab(state: VeridexUiState, vm: VeridexViewModel) {
    val zipRestorePicker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri: Uri? ->
        uri ?: return@rememberLauncherForActivityResult
        vm.restoreBackupZip(uri)
    }

    Surface(shape = RoundedCornerShape(14.dp), tonalElevation = 1.dp, modifier = Modifier.fillMaxWidth()) {
        Column(modifier = Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Text("화면 테마", style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.Bold)
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text("다크 모드")
                Switch(checked = state.isDarkTheme, onCheckedChange = { vm.setDarkTheme(it) })
            }
        }
    }

    // Global Overlay Opacity (0%..85% + presets + bulk apply)
    Surface(shape = RoundedCornerShape(14.dp), tonalElevation = 1.dp, modifier = Modifier.fillMaxWidth()) {
        Column(modifier = Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column(modifier = Modifier.weight(1f)) {
                    Text("명함 오버레이 투명도 전역 설정", style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.Bold)
                    Text(
                        "활성화 시 모든 명함 상세 헤더에 동일한 오버레이 농도(${(state.globalOverlayOpacity * 100).toInt()}%)를 적용합니다.",
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                Switch(
                    checked = state.globalOverlayEnabled,
                    onCheckedChange = { vm.setGlobalOverlayEnabled(it) },
                )
            }
            Slider(
                value = state.globalOverlayOpacity,
                onValueChange = { vm.setGlobalOverlayOpacity(it) },
                valueRange = 0f..VeridexHelpers.MAX_OVERLAY_OPACITY,
            )
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                listOf(0f to "0%", 0.15f to "15%", 0.25f to "25%", 0.45f to "45%", 0.65f to "65%").forEach { (v, label) ->
                    FilterChip(
                        selected = kotlin.math.abs(state.globalOverlayOpacity - v) < 0.02f,
                        onClick = { vm.setGlobalOverlayOpacity(v) },
                        label = { Text(label) },
                    )
                }
            }
            OutlinedButton(
                onClick = { vm.applyGlobalOverlayToAllCards() },
                modifier = Modifier.fillMaxWidth(),
            ) {
                Text("현재 값(${(state.globalOverlayOpacity * 100).toInt()}%)을 모든 저장 명함에 일괄 기록")
            }
        }
    }

    // Export / Backup / Restore
    Surface(shape = RoundedCornerShape(14.dp), tonalElevation = 1.dp, modifier = Modifier.fillMaxWidth()) {
        Column(modifier = Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text("내보내기 및 백업", style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.Bold)
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                OutlinedButton(onClick = { vm.shareExportCsv() }, modifier = Modifier.weight(1f)) {
                    Text("전체 CSV 공유")
                }
                OutlinedButton(onClick = { vm.shareExportVcard() }, modifier = Modifier.weight(1f)) {
                    Text("전체 vCard 공유")
                }
            }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                Button(onClick = { vm.shareBackupZip() }, modifier = Modifier.weight(1f)) {
                    Text("백업 ZIP 생성·공유")
                }
                OutlinedButton(
                    onClick = { zipRestorePicker.launch(arrayOf("application/zip", "application/octet-stream")) },
                    modifier = Modifier.weight(1f),
                ) {
                    Text("백업 ZIP 복원")
                }
            }
            TextButton(onClick = {}) {
                Text(
                    "VERIDEX v1.2.7 Android · Galaxy S23 Ultra (arm64-v8a)",
                    color = VeridexGold,
                    style = MaterialTheme.typography.labelSmall,
                )
            }
        }
    }
}
