package com.veridex.app

import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.viewModels
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.navigation.NavType
import androidx.navigation.compose.NavHost
import androidx.navigation.compose.composable
import androidx.navigation.compose.rememberNavController
import androidx.navigation.navArgument
import com.veridex.app.ui.components.DeviceLimitDialog
import com.veridex.app.ui.components.DuplicateConfirmDialog
import com.veridex.app.ui.components.FileDbPasswordDialog
import com.veridex.app.ui.screens.BatchImportScreen
import com.veridex.app.ui.screens.CameraCaptureScreen
import com.veridex.app.ui.screens.CardDetailScreen
import com.veridex.app.ui.screens.CardEditScreen
import com.veridex.app.ui.screens.CardListScreen
import com.veridex.app.ui.screens.CropInspectorScreen
import com.veridex.app.ui.screens.OriginalViewerScreen
import com.veridex.app.ui.screens.SettingsScreen
import com.veridex.app.ui.theme.VeridexTheme
import com.veridex.app.viewmodel.VeridexViewModel

class MainActivity : ComponentActivity() {
    private val vm: VeridexViewModel by viewModels()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        handleShareIntent(intent)

        setContent {
            val state by vm.uiState.collectAsState()
            VeridexTheme(darkTheme = state.isDarkTheme) {
                VeridexAppRoot(vm = vm)
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        handleShareIntent(intent)
    }

    private fun handleShareIntent(intent: Intent?) {
        intent ?: return
        val uris = mutableListOf<Uri>()
        when (intent.action) {
            Intent.ACTION_SEND -> {
                val uri = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                    intent.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java)
                } else {
                    @Suppress("DEPRECATION")
                    intent.getParcelableExtra(Intent.EXTRA_STREAM)
                }
                if (uri != null) uris.add(uri)
            }
            Intent.ACTION_SEND_MULTIPLE -> {
                val list = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                    intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM, Uri::class.java)
                } else {
                    @Suppress("DEPRECATION")
                    intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM)
                }
                if (list != null) uris.addAll(list)
            }
        }
        if (uris.isNotEmpty()) {
            vm.handleIncomingShareUris(uris)
        }
    }
}

@Composable
private fun VeridexAppRoot(vm: VeridexViewModel) {
    val navController = rememberNavController()
    val state by vm.uiState.collectAsState()
    val snackbarHostState = remember { SnackbarHostState() }
    var cameraInitialFront by remember { mutableStateOf(true) }

    LaunchedEffect(Unit) {
        vm.messages.collect { msg ->
            snackbarHostState.showSnackbar(msg)
        }
    }

    LaunchedEffect(Unit) {
        vm.pendingNavRoute.collect { route ->
            navController.navigate(route) {
                launchSingleTop = true
            }
        }
    }

    Box(modifier = Modifier.fillMaxSize()) {
        NavHost(navController = navController, startDestination = "list") {
            composable("list") {
                CardListScreen(
                    state = state,
                    vm = vm,
                    onOpenDetail = { id -> navController.navigate("detail/$id") },
                    onNewCard = { navController.navigate("edit/new") },
                    onOpenEdit = { id -> navController.navigate("edit/$id") },
                    onOpenViewer = { id -> navController.navigate("viewer/$id") },
                    onOpenCrop = { id -> navController.navigate("crop/$id") },
                    onOpenBatch = { navController.navigate("batch") },
                    onOpenSettings = { navController.navigate("settings") },
                )
            }
            composable(
                "detail/{cardId}",
                arguments = listOf(navArgument("cardId") { type = NavType.StringType }),
            ) { backStack ->
                val cardId = backStack.arguments?.getString("cardId") ?: return@composable
                CardDetailScreen(
                    cardId = cardId,
                    state = state,
                    vm = vm,
                    onBack = { navController.popBackStack() },
                    onEdit = { id -> navController.navigate("edit/$id") },
                    onOpenViewer = { id -> navController.navigate("viewer/$id") },
                    onOpenCrop = { id -> navController.navigate("crop/$id") },
                )
            }
            composable(
                "edit/{cardId}",
                arguments = listOf(navArgument("cardId") { type = NavType.StringType }),
            ) { backStack ->
                val raw = backStack.arguments?.getString("cardId") ?: "new"
                CardEditScreen(
                    cardId = raw,
                    state = state,
                    vm = vm,
                    onBack = { navController.popBackStack() },
                    onOpenCamera = { isFront ->
                        cameraInitialFront = isFront
                        navController.navigate("camera")
                    },
                    onSaved = { savedId ->
                        navController.navigate("detail/$savedId") {
                            popUpTo("list")
                        }
                    },
                )
            }
            composable("camera") {
                CameraCaptureScreen(
                    initialFront = cameraInitialFront,
                    vm = vm,
                    onCaptured = { navController.popBackStack() },
                    onBack = { navController.popBackStack() },
                )
            }
            composable("batch") {
                BatchImportScreen(
                    state = state,
                    vm = vm,
                    onBack = { navController.popBackStack() },
                    onSavedAll = {
                        navController.popBackStack("list", inclusive = false)
                    },
                )
            }
            composable(
                "viewer/{cardId}",
                arguments = listOf(navArgument("cardId") { type = NavType.StringType }),
            ) { backStack ->
                val cardId = backStack.arguments?.getString("cardId") ?: return@composable
                OriginalViewerScreen(
                    cardId = cardId,
                    state = state,
                    vm = vm,
                    onBack = { navController.popBackStack() },
                )
            }
            composable(
                "crop/{cardId}",
                arguments = listOf(navArgument("cardId") { type = NavType.StringType }),
            ) { backStack ->
                val cardId = backStack.arguments?.getString("cardId") ?: return@composable
                CropInspectorScreen(
                    cardId = cardId,
                    vm = vm,
                    onBack = { navController.popBackStack() },
                )
            }
            composable("settings") {
                SettingsScreen(
                    state = state,
                    vm = vm,
                    onBack = { navController.popBackStack() },
                )
            }
        }

        // Global modals
        state.pendingPasswordDialog?.let { req ->
            FileDbPasswordDialog(
                req = req,
                onDismiss = { vm.dismissPasswordDialog() },
                onConfirm = { pw -> vm.onPasswordDialogConfirm(pw) },
            )
        }

        state.pendingDeviceLimit?.let { limit ->
            DeviceLimitDialog(
                payload = limit,
                onDismiss = { vm.dismissDeviceLimitDialog() },
                onEvictAndSync = { victim -> vm.resolveDeviceLimitEvictAndSync(victim) },
            )
        }

        if (state.pendingDuplicates.isNotEmpty()) {
            DuplicateConfirmDialog(
                matches = state.pendingDuplicates,
                onMerge = { existingId ->
                    vm.resolveDuplicateMerge(existingId) { merged ->
                        navController.navigate("detail/${merged.id}") {
                            popUpTo("list")
                        }
                    }
                },
                onSaveSeparate = {
                    vm.resolveDuplicateSaveSeparate { saved ->
                        navController.navigate("detail/${saved.id}") {
                            popUpTo("list")
                        }
                    }
                },
                onDismiss = { vm.dismissDuplicateDialog() },
            )
        }

        // Busy indicator overlay
        if (state.isBusy) {
            Box(
                modifier = Modifier
                    .fillMaxSize()
                    .background(Color.Black.copy(alpha = 0.35f)),
                contentAlignment = Alignment.Center,
            ) {
                Surface(shape = RoundedCornerShape(16.dp), shadowElevation = 8.dp) {
                    Column(
                        modifier = Modifier.padding(horizontal = 28.dp, vertical = 22.dp),
                        horizontalAlignment = Alignment.CenterHorizontally,
                        verticalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        CircularProgressIndicator()
                        Text(
                            state.busyMessage ?: "처리 중...",
                            style = MaterialTheme.typography.bodyMedium,
                            fontWeight = FontWeight.Medium,
                        )
                    }
                }
            }
        }

        SnackbarHost(
            hostState = snackbarHostState,
            modifier = Modifier
                .align(Alignment.BottomCenter)
                .padding(bottom = 16.dp),
        )
    }
}
