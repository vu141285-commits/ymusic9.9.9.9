package io.ymusic.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Cast
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Link
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material.icons.filled.Tv
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import kotlinx.coroutines.launch

internal data class CastDevice(
    val id: String,
    val name: String,
    val dialAppUrl: String? = null,
    val location: String = "",
)

internal interface TvCastController {
    suspend fun discover(): List<CastDevice>
    suspend fun cast(device: CastDevice, videoId: String, startSec: Long): Boolean
    fun openCastSettings()
    fun openPairPage()
}

@Composable
internal expect fun rememberTvCastController(): TvCastController

@Composable
internal fun TvCastSheet(
    videoId: String,
    startSec: Long,
    onDismiss: () -> Unit,
) {
    val controller = rememberTvCastController()
    val scope = rememberCoroutineScope()
    var devices by remember { mutableStateOf<List<CastDevice>>(emptyList()) }
    var scanning by remember { mutableStateOf(true) }
    var sendingId by remember { mutableStateOf<String?>(null) }
    var statusText by remember { mutableStateOf<String?>(null) }
    var showAddOptions by remember { mutableStateOf(false) }

    fun startScan() {
        scanning = true
        statusText = null
        scope.launch {
            devices = controller.discover()
            scanning = false
        }
    }

    LaunchedEffect(Unit) { startScan() }

    Dialog(
        onDismissRequest = onDismiss,
        properties = DialogProperties(usePlatformDefaultWidth = false),
    ) {
        Box(
            Modifier
                .fillMaxWidth()
                .padding(horizontal = 16.dp),
            contentAlignment = Alignment.Center,
        ) {
            Surface(
                shape = RoundedCornerShape(16.dp),
                color = Color.White,
                shadowElevation = 8.dp,
                modifier = Modifier.fillMaxWidth(),
            ) {
                Column(Modifier.fillMaxWidth()) {
                    // Header: "Chon mot thiet bi" + nut quet lai (↻) + dong (X)
                    Row(
                        Modifier
                            .fillMaxWidth()
                            .padding(start = 18.dp, end = 6.dp, top = 12.dp, bottom = 6.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(
                            "Chọn một thiết bị",
                            fontSize = 16.sp,
                            fontWeight = FontWeight.SemiBold,
                            color = Color(0xFF0F0F0F),
                        )
                        Spacer(Modifier.width(4.dp))
                        IconButton(
                            onClick = { if (!scanning) startScan() },
                            modifier = Modifier.size(36.dp),
                        ) {
                            if (scanning) {
                                CircularProgressIndicator(
                                    modifier = Modifier.size(16.dp),
                                    strokeWidth = 2.dp,
                                    color = Color(0xFF606060),
                                )
                            } else {
                                Icon(
                                    Icons.Default.Refresh,
                                    contentDescription = "Quét lại thiết bị",
                                    tint = Color(0xFF606060),
                                    modifier = Modifier.size(20.dp),
                                )
                            }
                        }
                        Box(Modifier.weight(1f))
                        IconButton(onClick = onDismiss, modifier = Modifier.size(36.dp)) {
                            Icon(
                                Icons.Default.Close,
                                contentDescription = "Đóng",
                                tint = Color(0xFF606060),
                                modifier = Modifier.size(20.dp),
                            )
                        }
                    }

                    // Danh sach TV / FPT Play Box quet duoc
                    if (devices.isEmpty()) {
                        Row(
                            Modifier
                                .fillMaxWidth()
                                .padding(horizontal = 18.dp, vertical = 14.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Text(
                                if (scanning) "Đang tìm TV & FPT Play Box cùng Wi-Fi..."
                                else "Chưa thấy TV hỗ trợ DIAL. Hãy chắc chắn điện thoại và TV chung mạng Wi-Fi.",
                                fontSize = 13.sp,
                                color = Color(0xFF606060),
                            )
                        }
                    } else {
                        devices.forEach { device ->
                            val isSending = sendingId == device.id
                            Row(
                                Modifier
                                    .fillMaxWidth()
                                    .background(if (isSending) Color(0xFFEFEFEF) else Color.Transparent)
                                    .clickable(enabled = !isSending) {
                                        sendingId = device.id
                                        statusText = "Đang gửi tới " + device.name + "..."
                                        scope.launch {
                                            val ok = controller.cast(device, videoId, startSec)
                                            sendingId = null
                                            statusText = if (ok) {
                                                "Đã phát lên " + device.name + "!"
                                            } else {
                                                "Không tự mở được YouTube trên " + device.name + ". Hãy mở sẵn app YouTube trên TV hoặc dùng Cast hệ thống."
                                            }
                                        }
                                    }
                                    .padding(horizontal = 18.dp, vertical = 14.dp),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(16.dp),
                            ) {
                                Icon(
                                    Icons.Default.Tv,
                                    contentDescription = null,
                                    tint = Color(0xFF0F0F0F),
                                    modifier = Modifier.size(24.dp),
                                )
                                Text(
                                    device.name,
                                    fontSize = 15.sp,
                                    color = Color(0xFF0F0F0F),
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                    modifier = Modifier.weight(1f),
                                )
                                if (isSending) {
                                    CircularProgressIndicator(
                                        modifier = Modifier.size(16.dp),
                                        strokeWidth = 2.dp,
                                        color = Color(0xFFFF0033),
                                    )
                                }
                            }
                        }
                    }

                    if (statusText != null) {
                        Text(
                            statusText.orEmpty(),
                            fontSize = 12.sp,
                            color = Color(0xFF333333),
                            modifier = Modifier
                                .fillMaxWidth()
                                .background(Color(0xFFF6F6F6))
                                .padding(horizontal = 18.dp, vertical = 8.dp),
                        )
                    }

                    HorizontalDivider(color = Color(0xFFEAEAEA))

                    // Nut "+ Them thiet bi"
                    Row(
                        Modifier
                            .fillMaxWidth()
                            .clickable { showAddOptions = !showAddOptions }
                            .padding(horizontal = 18.dp, vertical = 14.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(16.dp),
                    ) {
                        Icon(
                            Icons.Default.Add,
                            contentDescription = null,
                            tint = Color(0xFF0F0F0F),
                            modifier = Modifier.size(24.dp),
                        )
                        Text(
                            "Thêm thiết bị",
                            fontSize = 15.sp,
                            color = Color(0xFF0F0F0F),
                        )
                    }

                    if (showAddOptions) {
                        Column(
                            Modifier
                                .fillMaxWidth()
                                .background(Color(0xFFFAFAFA))
                                .padding(bottom = 6.dp),
                        ) {
                            Row(
                                Modifier
                                    .fillMaxWidth()
                                    .clickable {
                                        controller.openCastSettings()
                                        onDismiss()
                                    }
                                    .padding(horizontal = 24.dp, vertical = 11.dp),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(12.dp),
                            ) {
                                Icon(Icons.Default.Cast, null, tint = Color(0xFF0F0F0F), modifier = Modifier.size(20.dp))
                                Text("Mở Cast / Smart View của điện thoại", fontSize = 13.5.sp, color = Color(0xFF0F0F0F))
                            }
                            Row(
                                Modifier
                                    .fillMaxWidth()
                                    .clickable {
                                        controller.openPairPage()
                                        onDismiss()
                                    }
                                    .padding(horizontal = 24.dp, vertical = 11.dp),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(12.dp),
                            ) {
                                Icon(Icons.Default.Link, null, tint = Color(0xFF0F0F0F), modifier = Modifier.size(20.dp))
                                Text("Liên kết bằng mã TV (youtube.com/pair)", fontSize = 13.5.sp, color = Color(0xFF0F0F0F))
                            }
                        }
                    }

                    Spacer(Modifier.height(6.dp))
                }
            }
        }
    }
}