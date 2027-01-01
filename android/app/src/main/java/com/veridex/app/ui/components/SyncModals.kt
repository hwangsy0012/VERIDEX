package com.veridex.app.ui.components

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import com.veridex.app.bridge.DeviceLimitPayload
import com.veridex.app.bridge.DuplicateMatchDto
import com.veridex.app.ui.theme.VeridexDanger
import com.veridex.app.ui.theme.VeridexSuccess

data class PasswordDialogRequest(
    val displayName: String,
    val isExistingEncrypted: Boolean,
    val isChangeMode: Boolean,
    val errorHint: String? = null,
)

@Composable
fun FileDbPasswordDialog(
    req: PasswordDialogRequest,
    onDismiss: () -> Unit,
    onConfirm: (password: String) -> Unit,
) {
    val needConfirm = req.isChangeMode || !req.isExistingEncrypted
    var password by remember(req) { mutableStateOf("") }
    var confirm by remember(req) { mutableStateOf("") }
    var localErr by remember(req) { mutableStateOf<String?>(null) }

    val title = when {
        req.isChangeMode -> "경량 파일 DB 암호 변경"
        req.isExistingEncrypted -> "경량 파일 DB 암호 입력"
        else -> "경량 파일 DB 암호 설정"
    }

    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(title, fontWeight = FontWeight.Bold) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(
                    "대상 파일: ${req.displayName}",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Text(
                    "암호는 Android Keystore 보안 저장소에 보관되어 다음부터 자동으로 접속됩니다.",
                    style = MaterialTheme.typography.bodySmall,
                    color = VeridexSuccess,
                )
                val shownErr = localErr ?: req.errorHint
                if (!shownErr.isNullOrBlank()) {
                    Text(
                        shownErr,
                        style = MaterialTheme.typography.bodySmall,
                        color = VeridexDanger,
                        fontWeight = FontWeight.SemiBold,
                    )
                }
                OutlinedTextField(
                    value = password,
                    onValueChange = { password = it; localErr = null },
                    label = { Text("암호") },
                    singleLine = true,
                    visualTransformation = PasswordVisualTransformation(),
                    modifier = Modifier.fillMaxWidth(),
                )
                if (needConfirm) {
                    OutlinedTextField(
                        value = confirm,
                        onValueChange = { confirm = it; localErr = null },
                        label = { Text("암호 확인") },
                        singleLine = true,
                        visualTransformation = PasswordVisualTransformation(),
                        modifier = Modifier.fillMaxWidth(),
                    )
                }
            }
        },
        confirmButton = {
            Button(
                onClick = {
                    val pw = password.trim()
                    when {
                        pw.isEmpty() -> localErr = "암호를 입력해 주세요."
                        needConfirm && pw != confirm.trim() -> localErr = "암호와 확인 값이 일치하지 않습니다."
                        else -> onConfirm(pw)
                    }
                },
            ) {
                Text("확인")
            }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) { Text("취소") }
        },
    )
}

@Composable
fun DeviceLimitDialog(
    payload: DeviceLimitPayload,
    onDismiss: () -> Unit,
    onEvictAndSync: (victimDeviceName: String) -> Unit,
) {
    var selected by remember(payload) {
        mutableStateOf(payload.existingDevices.firstOrNull()?.name ?: "")
    }

    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("동기화 디바이스 한도 초과 (최대 5개)", fontWeight = FontWeight.Bold) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Text(
                    "6번째 디바이스('${payload.incomingDevice}')가 동기화를 요청했습니다. 삭제할 기존 디바이스를 선택하세요.",
                    style = MaterialTheme.typography.bodySmall,
                )
                Spacer(Modifier.height(4.dp))
                payload.existingDevices.forEach { dev ->
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clickable { selected = dev.name }
                            .padding(vertical = 4.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        RadioButton(
                            selected = selected == dev.name,
                            onClick = { selected = dev.name },
                        )
                        Spacer(Modifier.width(6.dp))
                        Column {
                            Text(
                                "${dev.name} (${dev.columnName})",
                                style = MaterialTheme.typography.bodyMedium,
                                fontWeight = FontWeight.SemiBold,
                            )
                            Text(
                                "최근 동기화: ${dev.lastSyncedAt.take(16).replace('T', ' ')}",
                                style = MaterialTheme.typography.labelSmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                }
            }
        },
        confirmButton = {
            Button(
                colors = ButtonDefaults.buttonColors(containerColor = VeridexDanger),
                enabled = selected.isNotBlank(),
                onClick = { onEvictAndSync(selected) },
            ) {
                Text("삭제 후 동기화 계속")
            }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) { Text("취소") }
        },
    )
}

@Composable
fun DuplicateConfirmDialog(
    matches: List<DuplicateMatchDto>,
    onMerge: (existingId: String) -> Unit,
    onSaveSeparate: () -> Unit,
    onDismiss: () -> Unit,
) {
    val first = matches.firstOrNull() ?: return
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("중복 명함 감지", fontWeight = FontWeight.Bold) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Text("동일하거나 유사한 기존 명함이 발견되었습니다.")
                matches.forEach { m ->
                    Text(
                        "• ${m.existingName} · ${m.existingCompany} (${m.reasonsKo.joinToString(", ")})",
                        style = MaterialTheme.typography.bodySmall,
                        fontWeight = FontWeight.Medium,
                    )
                }
            }
        },
        confirmButton = {
            Button(onClick = { onMerge(first.existingCardId) }) {
                Text("기존 명함에 병합")
            }
        },
        dismissButton = {
            Row {
                TextButton(onClick = onSaveSeparate) { Text("별도 저장") }
                TextButton(onClick = onDismiss) { Text("취소") }
            }
        },
    )
}
