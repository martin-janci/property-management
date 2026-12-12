package three.two.bit.ppt.reality.ui.alerts

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.TrendingDown
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.DoneAll
import androidx.compose.material.icons.filled.MarkEmailRead
import androidx.compose.material.icons.filled.NotificationsNone
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import three.two.bit.ppt.reality.R
import three.two.bit.ppt.reality.api.ApiConfig
import three.two.bit.ppt.reality.auth.AuthState
import three.two.bit.ppt.reality.auth.GuardDecision
import three.two.bit.ppt.reality.auth.SsoService
import three.two.bit.ppt.reality.auth.authGuardDecision
import three.two.bit.ppt.reality.notifications.NotificationEntry
import three.two.bit.ppt.reality.notifications.NotificationRepository
import three.two.bit.ppt.reality.notifications.NotificationType
import three.two.bit.ppt.reality.ui.common.EmptyState
import three.two.bit.ppt.reality.ui.common.ErrorState

/**
 * Alerts inbox — the signed-in user's favorite-listing alerts (price and status changes).
 *
 * reality-server has no generic notification inbox; [NotificationRepository] serves the feed from
 * `/api/v1/favorites/alerts`, with per-alert mark-read (`POST …/{id}/read`), mark-all-read (`POST
 * …/read-all`) and dismiss (`DELETE …/{id}`). Tapping an alert marks it read and opens its listing.
 *
 * Epic 48 - Story 48.4: Portal Mobile Alerts.
 */
@Composable
fun AlertsScreen(
    ssoService: SsoService,
    onBackClick: () -> Unit,
    onListingClick: (listingId: String) -> Unit,
    onSignInClick: () -> Unit,
) {
    val scope = rememberCoroutineScope()
    val authState by ssoService.authState.collectAsState()

    val repository =
        remember(authState) {
            val token = (authState as? AuthState.Authenticated)?.sessionToken
            NotificationRepository(baseUrl = ApiConfig.requireBaseUrl(), sessionToken = token)
        }

    var alerts by remember { mutableStateOf<List<NotificationEntry>>(emptyList()) }
    var isLoading by remember { mutableStateOf(true) }
    var loadFailed by remember { mutableStateOf(false) }
    var reloadKey by remember { mutableIntStateOf(0) }

    LaunchedEffect(authState, reloadKey) {
        if (authState !is AuthState.Authenticated) return@LaunchedEffect
        isLoading = true
        loadFailed = false
        repository
            .getNotifications(pageSize = 50)
            .onSuccess { alerts = it.notifications }
            .onFailure { loadFailed = true }
        isLoading = false
    }

    val markRead: (String) -> Unit = { id ->
        scope.launch {
            repository.markAsRead(id).onSuccess {
                alerts = alerts.map { if (it.id == id) it.copy(isRead = true) else it }
            }
        }
    }

    Surface(modifier = Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
        Column(modifier = Modifier.fillMaxSize()) {
            Row(
                modifier =
                    Modifier.fillMaxWidth()
                        .padding(start = 4.dp, end = 8.dp, top = 14.dp, bottom = 6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                IconButton(onClick = onBackClick) {
                    Icon(
                        Icons.AutoMirrored.Filled.ArrowBack,
                        contentDescription = stringResource(R.string.cd_back),
                        tint = MaterialTheme.colorScheme.onSurface,
                    )
                }
                Text(
                    text = stringResource(R.string.alerts_title),
                    style = MaterialTheme.typography.headlineSmall,
                    fontWeight = FontWeight.Bold,
                    color = MaterialTheme.colorScheme.onSurface,
                    modifier = Modifier.weight(1f),
                )
                if (alerts.any { !it.isRead }) {
                    IconButton(
                        onClick = {
                            scope.launch {
                                repository.markAllAsRead().onSuccess {
                                    alerts = alerts.map { it.copy(isRead = true) }
                                }
                            }
                        },
                    ) {
                        Icon(
                            Icons.Default.DoneAll,
                            contentDescription = stringResource(R.string.alerts_mark_all_read),
                            tint = MaterialTheme.colorScheme.onSurface,
                        )
                    }
                }
            }

            when (authGuardDecision(authState)) {
                GuardDecision.NOT_SIGNED_IN ->
                    Column(
                        modifier = Modifier.fillMaxSize().padding(32.dp),
                        horizontalAlignment = Alignment.CenterHorizontally,
                        verticalArrangement = Arrangement.Center,
                    ) {
                        Text(
                            text = stringResource(R.string.alerts_sign_in_required),
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        Spacer(modifier = Modifier.height(16.dp))
                        Button(onClick = onSignInClick) {
                            Text(stringResource(R.string.sign_in))
                        }
                    }
                GuardDecision.LOADING ->
                    Box(modifier = Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                        CircularProgressIndicator()
                    }
                GuardDecision.CONTENT ->
                    when {
                        isLoading && alerts.isEmpty() ->
                            Box(
                                modifier = Modifier.fillMaxSize(),
                                contentAlignment = Alignment.Center,
                            ) {
                                CircularProgressIndicator()
                            }
                        loadFailed && alerts.isEmpty() ->
                            ErrorState(
                                title = stringResource(R.string.alerts_load_failed),
                                description = null,
                                onRetry = { reloadKey++ },
                                retryLabel = stringResource(R.string.retry),
                            )
                        alerts.isEmpty() ->
                            EmptyState(
                                title = stringResource(R.string.alerts_empty_title),
                                description = stringResource(R.string.alerts_empty_description),
                                icon = "🔔",
                            )
                        else ->
                            LazyColumn(
                                modifier = Modifier.fillMaxSize(),
                                contentPadding = PaddingValues(bottom = 24.dp),
                            ) {
                                items(alerts, key = { it.id }) { alert ->
                                    AlertRow(
                                        alert = alert,
                                        onClick = {
                                            if (!alert.isRead) markRead(alert.id)
                                            alert.listingId?.let(onListingClick)
                                        },
                                        onMarkRead = { markRead(alert.id) },
                                        onDelete = {
                                            scope.launch {
                                                repository.deleteNotification(alert.id).onSuccess {
                                                    alerts = alerts.filterNot { it.id == alert.id }
                                                }
                                            }
                                        },
                                    )
                                    HorizontalDivider(
                                        modifier = Modifier.padding(start = 70.dp),
                                        thickness = 1.dp,
                                        color = MaterialTheme.colorScheme.outlineVariant,
                                    )
                                }
                            }
                    }
            }
        }
    }
}

@Composable
private fun AlertRow(
    alert: NotificationEntry,
    onClick: () -> Unit,
    onMarkRead: () -> Unit,
    onDelete: () -> Unit,
) {
    Row(
        modifier =
            Modifier.fillMaxWidth()
                .clickable(onClick = onClick)
                .padding(start = 16.dp, end = 4.dp, top = 12.dp, bottom = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(
            modifier =
                Modifier.size(40.dp)
                    .clip(RoundedCornerShape(10.dp))
                    .background(MaterialTheme.colorScheme.surfaceVariant),
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                imageVector =
                    if (alert.type == NotificationType.PRICE_DROP) {
                        Icons.AutoMirrored.Filled.TrendingDown
                    } else {
                        Icons.Default.NotificationsNone
                    },
                contentDescription = null,
                modifier = Modifier.size(20.dp),
                tint = MaterialTheme.colorScheme.onSurface,
            )
        }
        Spacer(modifier = Modifier.width(14.dp))
        Column(modifier = Modifier.weight(1f)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                if (!alert.isRead) {
                    Box(
                        modifier =
                            Modifier.size(8.dp)
                                .clip(CircleShape)
                                .background(MaterialTheme.colorScheme.primary),
                    )
                    Spacer(modifier = Modifier.width(6.dp))
                }
                Text(
                    text = alert.title,
                    style = MaterialTheme.typography.bodyMedium,
                    fontWeight = if (alert.isRead) FontWeight.Medium else FontWeight.Bold,
                    color = MaterialTheme.colorScheme.onSurface,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            if (alert.body.isNotBlank()) {
                Spacer(modifier = Modifier.height(2.dp))
                Text(
                    text = alert.body,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            Spacer(modifier = Modifier.height(2.dp))
            Text(
                text = alert.createdAt.take(10),
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        if (!alert.isRead) {
            IconButton(onClick = onMarkRead) {
                Icon(
                    Icons.Default.MarkEmailRead,
                    contentDescription = stringResource(R.string.alerts_mark_read),
                    tint = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
        IconButton(onClick = onDelete) {
            Icon(
                Icons.Default.Delete,
                contentDescription = stringResource(R.string.delete),
                tint = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}
