package com.ardia.android.ui

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.layout.wrapContentWidth
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.util.VelocityTracker
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.util.lerp
import com.ardia.android.browse.Browser
import com.ardia.android.browse.LibrarySection
import com.ardia.android.browse.Surface
import com.ardia.android.browse.TabGroupWords
import com.ardia.android.browse.addToTabGroup
import com.ardia.android.browse.removeFromTabGroups
import com.ardia.android.browse.tidyTabs
import com.ardia.android.browse.undoTidy
import com.ardia.android.browse.closeDuplicateTabs
import com.ardia.android.browse.duplicateTabIds
import com.ardia.android.browse.recentlyClosedTabs
import com.ardia.android.browse.reopenClosedTab
import com.ardia.android.browse.restoreClosedTabs
import com.ardia.android.theme.MaterialType
import com.ardia.design.ArdiaSymbols
import com.ardia.design.Corners
import com.ardia.design.LocalReduceMotion
import com.ardia.design.Radius
import com.ardia.mobile.DeviceKind
import com.ardia.mobile.Tab
import com.ardia.mobile.TabAction
import com.ardia.mobile.TabGroup
import com.ardia.mobile.ViewDevice
import com.ardia.mobile.ViewProfile
import kotlin.math.abs
import kotlin.math.max
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

object DeckMenuWords {
    const val recentlyClosed = "Recently Closed Tabs"
    const val nothingClosed = "Tabs you close appear here."
    const val undo = "Undo"
    const val copyLink = "Copy Link"
    const val share = "Share"
    const val sendToDevice = "Send to Device"
    const val moveToSpace = "Move to Space"
    const val addToGroup = "Add to Group"
    const val closeTab = "Close Tab"
    const val tabOptions = "Tab Options"

    fun sendTo(name: String): String = "Send to ${name.ifBlank { "Mac" }}"

    fun closeDuplicates(count: Int): String = "Close Duplicate Tabs ($count)"

    fun closedDuplicates(count: Int): String = if (count == 1) "Closed 1 duplicate tab" else "Closed $count duplicate tabs"

    fun movedToSpace(name: String): String = "Moved to $name"
}

data class DeckCardMenuModel(
    val showLinkActions: Boolean,
    val sendDevices: List<ViewDevice>,
    val otherSpaces: List<ViewProfile>,
    val currentGroup: TabGroup?,
    val otherGroups: List<TabGroup>,
)

fun deckCardMenuModel(
    tab: Tab,
    syncEnabled: Boolean,
    profiles: List<ViewProfile>,
    currentSpaceId: String?,
    groups: List<TabGroup>,
    sendDevices: List<ViewDevice> = emptyList(),
): DeckCardMenuModel {
    val isWeb = isWebUrl(tab.url)
    val allowedSend = if (isWeb && syncEnabled && !tab.isPrivate) sendDevices else emptyList()
    val tabSpaceId = tab.spaceId ?: currentSpaceId
    val otherSpaces = if (isWeb && syncEnabled && !tab.isPrivate) {
        profiles.filter { it.syncId != tabSpaceId }
    } else {
        emptyList()
    }
    val currentGroup = groups.firstOrNull { tab.id in it.tabIds }
    val otherGroups = groups.filter { it.id != currentGroup?.id }
    return DeckCardMenuModel(
        showLinkActions = isWeb,
        sendDevices = allowedSend,
        otherSpaces = otherSpaces,
        currentGroup = currentGroup,
        otherGroups = otherGroups,
    )
}

internal fun moveTabToSpace(browser: Browser, tab: Tab, target: ViewProfile): Boolean {
    if (tab.isPrivate) return false
    val moved = browser.store.apply(TabAction.MoveToSpace(tab.id, target.syncId)) != null
    if (!moved) return false
    browser.removeFromTabGroups(listOf(tab.id))
    browser.notice(DeckMenuWords.movedToSpace(target.name))
    return true
}

private enum class DeckCardMenuPage { Main, SendToDevice, MoveToSpace, AddToGroup }

@Composable
internal fun DeckCardMenu(
    expanded: Boolean,
    onDismiss: () -> Unit,
    browser: Browser,
    tab: Tab,
    groups: List<TabGroup>,
    onNewGroup: (Tab) -> Unit,
    onClose: () -> Unit,
) {
    val context = LocalContext.current
    val scheme = MaterialTheme.colorScheme
    val snapshot by browser.snapshot.collectAsState()
    val syncState = syncStateOf(rememberAndroidSync())
    val syncEnabled = syncState?.isEnabled == true
    val profiles = syncedView(syncState)?.profiles.orEmpty()
    val currentSpaceId = shownProfile(profiles, snapshot.spaces)?.syncId
    val sendTargets = rememberSendToDeviceTargets(browser, tab, tab.url)
    val model = remember(tab, syncEnabled, profiles, currentSpaceId, groups, sendTargets) {
        deckCardMenuModel(tab, syncEnabled, profiles, currentSpaceId, groups, sendTargets?.devices.orEmpty())
    }
    var page by remember(tab.id) { mutableStateOf(DeckCardMenuPage.Main) }
    LaunchedEffect(expanded) {
        if (!expanded) page = DeckCardMenuPage.Main
    }
    val sendTo: (ViewDevice) -> Unit = { device ->
        val targets = sendTargets
        if (targets != null) {
            SendToDevice.send(browser, targets.sync, targets.app.scope, tab, tab.url, tab.title.ifBlank { tab.url }, device)
        }
    }
    ExpressiveMenu(expanded = expanded, onDismissRequest = onDismiss) {
        when (page) {
            DeckCardMenuPage.Main -> {
                if (model.showLinkActions) {
                    menuItem(
                        text = { Text(DeckMenuWords.copyLink) },
                        leadingIcon = { Symbol(ArdiaSymbols.link) },
                        onClick = {
                            onDismiss()
                            copyLink(context, tab.url, tab.isPrivate)
                            browser.notice("Link Copied")
                        },
                    )
                    menuItem(
                        text = { Text(DeckMenuWords.share) },
                        leadingIcon = { Symbol(ArdiaSymbols.squareAndArrowUp) },
                        onClick = {
                            onDismiss()
                            runCatching { shareLink(context, tab.url, tab.title.ifBlank { null }) }
                        },
                    )
                    if (model.sendDevices.size == 1) {
                        val device = model.sendDevices[0]
                        menuItem(
                            text = { Text(DeckMenuWords.sendTo(device.name), maxLines = 1, overflow = TextOverflow.Ellipsis) },
                            leadingIcon = { Symbol(ArdiaSymbols.paperplaneFill) },
                            onClick = {
                                onDismiss()
                                sendTo(device)
                            },
                        )
                    } else if (model.sendDevices.size > 1) {
                        menuItem(
                            text = { Text(DeckMenuWords.sendToDevice) },
                            leadingIcon = { Symbol(ArdiaSymbols.paperplaneFill) },
                            trailingIcon = { Symbol(ArdiaSymbols.chevronRight, size = 16.dp) },
                            onClick = { page = DeckCardMenuPage.SendToDevice },
                        )
                    }
                    if (model.otherSpaces.isNotEmpty()) {
                        menuItem(
                            text = { Text(DeckMenuWords.moveToSpace) },
                            leadingIcon = { Symbol(ArdiaSymbols.squareStack) },
                            trailingIcon = { Symbol(ArdiaSymbols.chevronRight, size = 16.dp) },
                            onClick = { page = DeckCardMenuPage.MoveToSpace },
                        )
                    }
                    nextGroup()
                }
                if (model.otherGroups.isEmpty()) {
                    menuItem(
                        text = { Text(TabGroupWords.newGroupMenu) },
                        leadingIcon = { Symbol(ArdiaSymbols.plus) },
                        onClick = {
                            onDismiss()
                            onNewGroup(tab)
                        },
                    )
                } else {
                    menuItem(
                        text = { Text(DeckMenuWords.addToGroup) },
                        leadingIcon = { Symbol(ArdiaSymbols.squareStack) },
                        trailingIcon = { Symbol(ArdiaSymbols.chevronRight, size = 16.dp) },
                        onClick = { page = DeckCardMenuPage.AddToGroup },
                    )
                }
                if (model.currentGroup != null) {
                    menuItem(
                        text = { Text(TabGroupWords.removeFromGroup) },
                        leadingIcon = { Symbol(ArdiaSymbols.minus) },
                        onClick = {
                            onDismiss()
                            browser.removeFromTabGroups(listOf(tab.id))
                        },
                    )
                }
                nextGroup()
                menuItem(
                    text = { Text(DeckMenuWords.closeTab) },
                    leadingIcon = { Symbol(ArdiaSymbols.xmark) },
                    destructive = true,
                    onClick = {
                        onDismiss()
                        onClose()
                    },
                )
            }
            DeckCardMenuPage.SendToDevice -> {
                menuItem(
                    text = { Text(DeckMenuWords.sendToDevice) },
                    leadingIcon = { Symbol(ArdiaSymbols.chevronLeft, size = 18.dp) },
                    onClick = { page = DeckCardMenuPage.Main },
                )
                nextGroup()
                model.sendDevices.forEach { device ->
                    menuItem(
                        text = { Text(device.name, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                        leadingIcon = {
                            Symbol(if (device.kind == DeviceKind.MAC) ArdiaSymbols.laptopcomputer else ArdiaSymbols.iphone, size = 18.dp)
                        },
                        onClick = {
                            onDismiss()
                            sendTo(device)
                        },
                    )
                }
            }
            DeckCardMenuPage.MoveToSpace -> {
                menuItem(
                    text = { Text(DeckMenuWords.moveToSpace) },
                    leadingIcon = { Symbol(ArdiaSymbols.chevronLeft, size = 18.dp) },
                    onClick = { page = DeckCardMenuPage.Main },
                )
                nextGroup()
                model.otherSpaces.forEach { space ->
                    menuItem(
                        text = { Text(space.name, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                        leadingIcon = {
                            SpaceIconGlyph(space.icon, fallback = ArdiaSymbols.squareStack, size = 18.dp, tint = scheme.onSurfaceVariant)
                        },
                        onClick = {
                            onDismiss()
                            moveTabToSpace(browser, tab, space)
                        },
                    )
                }
            }
            DeckCardMenuPage.AddToGroup -> {
                menuItem(
                    text = { Text(DeckMenuWords.addToGroup) },
                    leadingIcon = { Symbol(ArdiaSymbols.chevronLeft, size = 18.dp) },
                    onClick = { page = DeckCardMenuPage.Main },
                )
                nextGroup()
                menuItem(
                    text = { Text(TabGroupWords.newGroupMenu) },
                    leadingIcon = { Symbol(ArdiaSymbols.plus) },
                    onClick = {
                        onDismiss()
                        onNewGroup(tab)
                    },
                )
                if (model.otherGroups.isNotEmpty()) {
                    nextGroup()
                    model.otherGroups.forEach { group ->
                        menuItem(
                            text = { Text(group.name, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                            leadingIcon = { Symbol(ArdiaSymbols.squareStack, size = 18.dp) },
                            onClick = {
                                onDismiss()
                                browser.addToTabGroup(group.id, listOf(tab.id))
                            },
                        )
                    }
                }
            }
        }
    }
}

@Composable
internal fun DeckTopBar(
    browser: Browser,
    incognito: Boolean,
    groups: List<TabGroup>,
    tabIds: List<String>,
    active: Boolean = true,
    activeGroup: TabGroup? = null,
    onCloseGroup: () -> Unit = {},
    onRenameGroup: (TabGroup) -> Unit,
) {
    val scheme = MaterialTheme.colorScheme
    val toasts = LocalToastCenter.current
    val snapshot by browser.snapshot.collectAsState()
    val surface by browser.surface.collectAsState()
    val syncState = syncStateOf(rememberAndroidSync())
    val profiles = syncedView(syncState)?.profiles.orEmpty()
    val header = remember(incognito, syncState?.isEnabled, profiles, snapshot.spaces) {
        deckHeaderState(incognito, syncState?.isEnabled == true, profiles, snapshot.spaces)
    }
    var menu by remember { mutableStateOf(false) }
    var closedSheet by remember { mutableStateOf(false) }
    var groupsSheet by remember { mutableStateOf(false) }
    var spacesOpen by remember { mutableStateOf(false) }
    LaunchedEffect(groups.isEmpty()) { if (groups.isEmpty()) groupsSheet = false }
    val duplicates = remember(snapshot, menu) { if (menu && !incognito) browser.duplicateTabIds().size else 0 }
    Box(Modifier.fillMaxSize()) {
        Row(
            Modifier
                .fillMaxWidth()
                .windowInsetsPadding(WindowInsets.statusBars)
                .height(Bar.touchTarget)
                .padding(horizontal = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            if (activeGroup != null) {
                Row(
                    modifier = Modifier
                        .padding(start = 8.dp)
                        .clip(CircleShape)
                        .background(scheme.surfaceContainerHigh)
                        .clickable(onClick = onCloseGroup)
                        .padding(start = 10.dp, end = 14.dp, top = 8.dp, bottom = 8.dp)
                        .semantics { contentDescription = "Back to Tab Groups" },
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    Symbol(ArdiaSymbols.chevronLeft, size = 16.dp, tint = scheme.onSurfaceVariant)
                    Text(activeGroup.name, style = MaterialType.titleSmall, color = scheme.onSurface, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
                Box(Modifier.weight(1f))
            } else {
                DeckHeaderTitle(
                    header = header,
                    active = active && surface == Surface.Deck,
                    canCommit = { browser.surface.value == Surface.Deck },
                    onSelectSpace = { id -> chooseSpace(browser, profiles, id) },
                    modifier = Modifier.weight(1f),
                )
            }
            if (syncState?.isEnabled == true) {
                BarIconButton(ArdiaSymbols.laptopcomputer, "Spaces", { spacesOpen = true })
            }
            Box {
                BarIconButton(ArdiaSymbols.ellipsis, "More", { menu = true }, modifier = Modifier.graphicsLayer { rotationZ = 90f })
                ExpressiveMenu(expanded = menu, onDismissRequest = { menu = false }) {
                    if (tabIds.size > 1) {
                        menuItem(text = { Text(TabGroupWords.tidyTabs) }, leadingIcon = { Symbol(ArdiaSymbols.sparkles) }, onClick = {
                            menu = false
                            val grouped = browser.tidyTabs(tabIds)
                            if (grouped == null) {
                                toasts?.show(ArdiaToast(key = "tidy", title = TabGroupWords.tidyFailed, tone = ToastTone.Warning, outcome = ToastOutcome.Warning))
                            } else if (grouped.isEmpty()) {
                                toasts?.show(ArdiaToast(key = "tidy", title = TabGroupWords.nothingToTidy, icon = ArdiaSymbols.sparkles))
                            } else {
                                toasts?.show(
                                    ArdiaToast(
                                        key = "tidy",
                                        title = TabGroupWords.grouped(grouped.size),
                                        icon = ArdiaSymbols.sparkles,
                                        action = ToastAction(DeckMenuWords.undo) { browser.undoTidy(grouped) },
                                        outcome = ToastOutcome.Success,
                                    ),
                                )
                            }
                        })
                    }
                    if (groups.isNotEmpty()) {
                        menuItem(text = { Text(TabGroupWords.tabGroups) }, leadingIcon = { Symbol(ArdiaSymbols.squareStack) }, onClick = { menu = false; groupsSheet = true })
                    }
                    if (!incognito) {
                        menuItem(text = { Text(DeckMenuWords.recentlyClosed) }, leadingIcon = { Symbol(ArdiaSymbols.arrowUturnBackward) }, onClick = { menu = false; closedSheet = true })
                        if (duplicates > 0) {
                            menuItem(text = { Text(DeckMenuWords.closeDuplicates(duplicates)) }, leadingIcon = { Symbol(ArdiaSymbols.squareOnSquare) }, onClick = {
                                menu = false
                                val closed = browser.closeDuplicateTabs()
                                if (closed.isNotEmpty()) {
                                    toasts?.show(
                                        ArdiaToast(
                                            key = "close-duplicates",
                                            title = DeckMenuWords.closedDuplicates(closed.size),
                                            icon = ArdiaSymbols.squareOnSquare,
                                            action = ToastAction(DeckMenuWords.undo) { browser.restoreClosedTabs(closed) },
                                            outcome = ToastOutcome.Success,
                                        ),
                                    )
                                }
                            })
                        }
                    }
                    nextGroup()
                    menuItem(text = { Text("Archive") }, leadingIcon = { Symbol(ArdiaSymbols.archivebox) }, onClick = { menu = false; browser.openArchive() })
                    menuItem(text = { Text("History") }, leadingIcon = { Symbol(ArdiaSymbols.clockArrowCirclepath) }, onClick = { menu = false; browser.openLibrary(LibrarySection.History) })
                    menuItem(text = { Text("Bookmarks") }, leadingIcon = { Symbol(ArdiaSymbols.folderFill) }, onClick = { menu = false; browser.openLibrary(LibrarySection.Bookmarks) })
                    menuItem(text = { Text("Downloads") }, leadingIcon = { Symbol(ArdiaSymbols.arrowDownCircleFill) }, onClick = { menu = false; browser.openLibrary(LibrarySection.Downloads) })
                    nextGroup()
                    menuItem(text = { Text("Settings") }, leadingIcon = { Symbol(ArdiaSymbols.gearshape) }, onClick = { menu = false; browser.openSettings() })
                }
            }
        }
    }
    if (closedSheet) {
        RecentlyClosedSheet(browser, onDismiss = { closedSheet = false })
    }
    if (groupsSheet && groups.isNotEmpty()) {
        TabGroupsSheet(browser, groups, onRename = { groupsSheet = false; onRenameGroup(it) }, onDismiss = { groupsSheet = false })
    }
    if (spacesOpen) {
        SyncedSpacesScreen(browser) { spacesOpen = false }
    }
}

@Composable
private fun DeckHeaderTitle(
    header: DeckHeaderState,
    active: Boolean,
    canCommit: () -> Boolean,
    onSelectSpace: (String) -> Unit,
    modifier: Modifier = Modifier,
) {
    val scheme = MaterialTheme.colorScheme
    when (header) {
        is DeckHeaderState.Plain -> {
            Text(
                header.title,
                modifier = modifier.padding(horizontal = 12.dp).semantics { heading() },
                style = MaterialType.titleMedium,
                color = scheme.onSurface,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        is DeckHeaderState.SingleSpace -> {
            Box(modifier.padding(start = 8.dp), contentAlignment = Alignment.CenterStart) {
                SingleSpacePill(header.profile)
            }
        }
        is DeckHeaderState.SpaceMenu -> {
            Box(modifier.padding(start = 8.dp), contentAlignment = Alignment.CenterStart) {
                SpaceSwitcherPill(
                    current = header.current,
                    profiles = header.profiles,
                    onSelectSpace = onSelectSpace,
                    active = active,
                    canCommit = canCommit,
                )
            }
        }
    }
}

@Composable
internal fun SingleSpacePill(
    profile: ViewProfile,
    modifier: Modifier = Modifier,
    containerColor: Color = MaterialTheme.colorScheme.surfaceContainerHigh,
    contentColor: Color = MaterialTheme.colorScheme.onSurface,
    iconTint: Color = MaterialTheme.colorScheme.onSurfaceVariant,
) {
    Row(
        modifier = modifier
            .heightIn(min = 40.dp)
            .clip(CircleShape)
            .background(containerColor)
            .padding(horizontal = 14.dp)
            .semantics(mergeDescendants = true) { heading() },
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        SpaceIconGlyph(profile.icon, fallback = null, size = 16.dp, tint = iconTint)
        Text(
            profile.name,
            style = MaterialType.titleMedium,
            color = contentColor,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

@Composable
internal fun SpaceSwitcherPill(
    current: ViewProfile,
    profiles: List<ViewProfile>,
    onSelectSpace: (String) -> Unit,
    modifier: Modifier = Modifier,
    containerColor: Color = MaterialTheme.colorScheme.surfaceContainerHigh,
    contentColor: Color = MaterialTheme.colorScheme.onSurface,
    iconTint: Color = MaterialTheme.colorScheme.onSurfaceVariant,
    externalPage: Int? = null,
    externalOffsetFraction: Float = 0f,
    active: Boolean = true,
    canCommit: () -> Boolean = { true },
) {
    val scheme = MaterialTheme.colorScheme
    var expanded by remember { mutableStateOf(false) }
    var dragHorizontal by remember { mutableStateOf(false) }
    var dragging by remember { mutableStateOf(false) }
    var liveOffset by remember { mutableFloatStateOf(0f) }
    var dragPreviewId by remember { mutableStateOf<String?>(null) }
    var pendingCommitId by remember { mutableStateOf<String?>(null) }
    var settleJob by remember { mutableStateOf<Job?>(null) }
    val switchGate = remember { SpaceSwitchGate(active) }
    val scope = rememberCoroutineScope()
    val haptics = LocalHapticFeedback.current
    val reduceMotion = LocalReduceMotion.current
    val density = LocalDensity.current
    val measurer = rememberTextMeasurer()
    val labelStyle = MaterialType.titleMedium
    val iconExtraPx = with(density) { 22.dp.toPx() }
    val verticalSpanPx = with(density) { 28.dp.toPx() }
    val horizontalGapPx = with(density) { 12.dp.toPx() }
    val minHorizontalSpanPx = with(density) { 36.dp.toPx() }
    val swipeThreshold = with(density) { 18.dp.toPx() }
    val flickVelocity = with(density) { 320.dp.toPx() }
    val settleSpring = remember {
        spring<Float>(dampingRatio = Spring.DampingRatioNoBouncy, stiffness = 420f, visibilityThreshold = 0.25f)
    }
    val labelBufferPx = with(density) { 2.dp.toPx() }
    val labelWidths = remember(profiles, labelStyle, density) {
        profiles.associate { profile ->
            val parsed = parseSpaceIcon(profile.icon)
            val hasIcon = parsed.emoji != null || parsed.symbol?.let(ArdiaSymbols::named) != null
            val textW = measurer.measure(profile.name, style = labelStyle, maxLines = 1, softWrap = false).size.width.toFloat()
            profile.syncId to (textW + labelBufferPx + if (hasIcon) iconExtraPx else 0f)
        }
    }
    val dragOffset = remember { Animatable(0f) }
    val latestProfiles by rememberUpdatedState(profiles)
    val latestCurrentId by rememberUpdatedState(current.syncId)
    val latestSelect by rememberUpdatedState(onSelectSpace)
    val latestReduceMotion by rememberUpdatedState(reduceMotion)
    val latestWidths by rememberUpdatedState(labelWidths)
    val latestActive by rememberUpdatedState(active)
    val latestCanCommit by rememberUpdatedState(canCommit)
    val activeSpan = { horizontal: Boolean, fromId: String, toId: String?, forward: Boolean ->
        if (!horizontal) {
            verticalSpanPx
        } else {
            val leadId = if (forward) fromId else (toId ?: fromId)
            max((latestWidths[leadId] ?: 0f) + horizontalGapPx, minHorizontalSpanPx)
        }
    }
    val settling = pendingCommitId != null && current.syncId == pendingCommitId
    LaunchedEffect(active) {
        switchGate.setActive(active)
        if (!active) {
            settleJob?.cancel()
            settleJob = null
            expanded = false
            dragging = false
            liveOffset = 0f
            dragPreviewId = null
            pendingCommitId = null
            dragOffset.snapTo(0f)
        }
    }
    LaunchedEffect(current.syncId, pendingCommitId) {
        if (pendingCommitId != null && current.syncId == pendingCommitId) {
            dragOffset.snapTo(0f)
            liveOffset = 0f
            dragPreviewId = null
            pendingCommitId = null
        }
    }
    fun animateToSpace(targetId: String, direction: Int, horizontal: Boolean) {
        if (targetId == latestCurrentId) return
        val token = switchGate.begin() ?: return
        val span = activeSpan(horizontal, latestCurrentId, targetId, direction >= 0)
        settleJob?.cancel()
        settleJob = scope.launch {
            dragging = false
            if (latestReduceMotion) {
                dragPreviewId = null
                pendingCommitId = null
                liveOffset = 0f
                dragOffset.snapTo(0f)
                if (switchGate.canCommit(token, latestCanCommit)) latestSelect(targetId)
                return@launch
            }
            dragHorizontal = horizontal
            dragPreviewId = targetId
            dragOffset.snapTo(0f)
            dragOffset.animateTo(
                if (direction >= 0) -span else span,
                tween(220, easing = EmphasizedDecelerate),
            )
            if (!switchGate.canCommit(token, latestCanCommit)) {
                dragOffset.snapTo(0f)
                dragPreviewId = null
                return@launch
            }
            pendingCommitId = targetId
            latestSelect(targetId)
        }
    }
    val stepSpace: (Int, Boolean) -> Boolean = { delta, horizontal ->
        val next = if (latestActive) stepSpaceId(latestProfiles, latestCurrentId, delta) else null
        if (next != null) {
            haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
            animateToSpace(next, delta, horizontal)
            true
        } else {
            false
        }
    }
    Box(modifier) {
        Row(
            modifier = Modifier
                .heightIn(min = 40.dp)
                .clip(CircleShape)
                .background(containerColor)
                .pointerInput(swipeThreshold, verticalSpanPx, minHorizontalSpanPx) {
                    var totalX = 0f
                    var totalY = 0f
                    var lockedHorizontal: Boolean? = null
                    var activeGesture = false
                    val tracker = VelocityTracker()
                    detectDragGestures(
                        onDragStart = {
                            if (!latestActive) {
                                activeGesture = false
                                return@detectDragGestures
                            }
                            activeGesture = true
                            settleJob?.cancel()
                            switchGate.invalidate()
                            totalX = 0f
                            totalY = 0f
                            lockedHorizontal = null
                            tracker.resetTracking()
                            if (pendingCommitId != null) {
                                pendingCommitId = null
                                dragPreviewId = null
                            }
                            liveOffset = 0f
                            dragging = true
                        },
                        onDragEnd = {
                            if (!activeGesture) return@detectDragGestures
                            activeGesture = false
                            val horizontal = lockedHorizontal ?: dragHorizontal
                            val currentOffset = liveOffset
                            val velocity = tracker.calculateVelocity().let { if (horizontal) it.x else it.y }
                            val directionHint = if (currentOffset != 0f) currentOffset else velocity
                            val delta = if (directionHint < 0f) 1 else -1
                            val flick = abs(velocity) >= flickVelocity && (currentOffset == 0f || velocity * currentOffset > 0f)
                            val commit = abs(currentOffset) >= swipeThreshold || flick
                            val nextId = if (commit) stepSpaceId(latestProfiles, latestCurrentId, delta) else null
                            val token = if (nextId != null) switchGate.begin() else null
                            val span = activeSpan(horizontal, latestCurrentId, nextId ?: dragPreviewId, delta > 0)
                            settleJob = scope.launch {
                                dragOffset.snapTo(currentOffset)
                                dragging = false
                                if (nextId != null && token != null) {
                                    dragPreviewId = nextId
                                    haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                                    if (!latestReduceMotion) {
                                        val target = if (delta > 0) -span else span
                                        val initialVelocity = velocity.coerceIn(-span * 12f, span * 12f)
                                        dragOffset.animateTo(target, settleSpring, initialVelocity)
                                    }
                                    if (!switchGate.canCommit(token, latestCanCommit)) {
                                        dragOffset.snapTo(0f)
                                        dragPreviewId = null
                                        return@launch
                                    }
                                    pendingCommitId = nextId
                                    latestSelect(nextId)
                                } else {
                                    val spec = if (latestReduceMotion) BrowserMotion.fade.spec() else settleSpring
                                    dragOffset.animateTo(0f, spec, velocity.coerceIn(-span * 10f, span * 10f))
                                    dragPreviewId = null
                                }
                            }
                            totalX = 0f
                            totalY = 0f
                            lockedHorizontal = null
                        },
                        onDragCancel = {
                            if (!activeGesture) return@detectDragGestures
                            activeGesture = false
                            val currentOffset = liveOffset
                            totalX = 0f
                            totalY = 0f
                            lockedHorizontal = null
                            settleJob = scope.launch {
                                dragOffset.snapTo(currentOffset)
                                dragging = false
                                val spec = if (latestReduceMotion) BrowserMotion.fade.spec() else settleSpring
                                dragOffset.animateTo(0f, spec)
                                dragPreviewId = null
                            }
                        },
                    ) { change, dragAmount ->
                        if (!activeGesture) return@detectDragGestures
                        change.consume()
                        totalX += dragAmount.x
                        totalY += dragAmount.y
                        tracker.addPosition(change.uptimeMillis, Offset(totalX, totalY))
                        val horizontal = lockedHorizontal ?: run {
                            val chosen = abs(totalX) >= abs(totalY)
                            lockedHorizontal = chosen
                            dragHorizontal = chosen
                            chosen
                        }
                        val raw = if (horizontal) totalX else totalY
                        val delta = if (raw < 0f) 1 else -1
                        val nextId = if (raw == 0f) null else stepSpaceId(latestProfiles, latestCurrentId, delta)
                        val span = activeSpan(horizontal, latestCurrentId, nextId, delta > 0)
                        dragPreviewId = nextId
                        liveOffset = raw.coerceIn(-span, span)
                    }
                }
                .clickable(enabled = active, role = Role.DropdownList, onClickLabel = "Switch Space") { expanded = true }
                .padding(start = 14.dp, end = 10.dp)
                .semantics(mergeDescendants = true) {
                    heading()
                    contentDescription = "Space, ${current.name}"
                    customActions = listOf(
                        CustomAccessibilityAction("Next Space") { stepSpace(1, false) },
                        CustomAccessibilityAction("Previous Space") { stepSpace(-1, false) },
                    )
                },
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            val ownOffsetPx = if (settling) 0f else if (dragging) liveOffset else dragOffset.value
            val ownPreview = if (settling) null else dragPreviewId?.let { id -> profiles.firstOrNull { it.syncId == id } }
            val useExternal = !dragging && ownOffsetPx == 0f && ownPreview == null && externalPage != null && externalOffsetFraction != 0f
            val baseProfile = if (useExternal) profiles.getOrNull(externalPage!!) ?: current else current
            val externalTarget = if (useExternal) {
                val delta = if (externalOffsetFraction > 0f) 1 else -1
                profiles.getOrNull(externalPage!! + delta)
            } else {
                null
            }
            val horizontal = if (useExternal) true else dragHorizontal
            val preview = if (useExternal) externalTarget else ownPreview
            val forward = if (useExternal) externalOffsetFraction > 0f else ownOffsetPx < 0f
            val span = activeSpan(horizontal, baseProfile.syncId, preview?.syncId, forward)
            val offsetPx = if (useExternal && externalTarget != null) {
                (-externalOffsetFraction).coerceIn(-1f, 1f) * span
            } else {
                ownOffsetPx
            }
            val progress = (abs(offsetPx) / span).coerceIn(0f, 1f)
            val widthProgress = progress * progress * (3f - 2f * progress)
            val currentWidth = labelWidths[baseProfile.syncId] ?: 0f
            val targetWidth = preview?.let { labelWidths[it.syncId] } ?: currentWidth
            val shownWidthDp = with(density) { lerp(currentWidth, targetWidth, widthProgress).toDp() }
            Box(
                modifier = Modifier
                    .heightIn(min = 40.dp)
                    .then(if (shownWidthDp > 0.dp) Modifier.width(shownWidthDp) else Modifier)
                    .clipToBounds(),
                contentAlignment = Alignment.CenterStart,
            ) {
                Row(
                    modifier = Modifier
                        .wrapContentWidth(Alignment.Start, unbounded = true)
                        .graphicsLayer {
                            if (horizontal) translationX = offsetPx else translationY = offsetPx
                            val s = if (preview != null) lerp(1f, 0.92f, progress) else 1f
                            scaleX = s
                            scaleY = s
                            alpha = if (preview != null) 1f - progress * 0.65f else 1f
                        },
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    SpaceIconGlyph(baseProfile.icon, fallback = null, size = 16.dp, tint = iconTint)
                    Text(
                        baseProfile.name,
                        style = labelStyle,
                        color = contentColor,
                        maxLines = 1,
                        softWrap = false,
                    )
                }
                if (preview != null && offsetPx != 0f) {
                    val incomingOffset = offsetPx + if (offsetPx < 0f) span else -span
                    Row(
                        modifier = Modifier
                            .wrapContentWidth(Alignment.Start, unbounded = true)
                            .graphicsLayer {
                                if (horizontal) translationX = incomingOffset else translationY = incomingOffset
                                val s = lerp(0.92f, 1f, progress)
                                scaleX = s
                                scaleY = s
                                alpha = 0.35f + progress * 0.65f
                            },
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        SpaceIconGlyph(preview.icon, fallback = null, size = 16.dp, tint = iconTint)
                        Text(
                            preview.name,
                            style = labelStyle,
                            color = contentColor,
                            maxLines = 1,
                            softWrap = false,
                        )
                    }
                }
            }
            Symbol(ArdiaSymbols.chevronDown, size = 18.dp, tint = iconTint)
        }
        ExpressiveMenu(expanded = expanded, onDismissRequest = { expanded = false }) {
            profiles.forEach { profile ->
                menuItem(
                    text = { Text(profile.name, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                    leadingIcon = {
                        SpaceIconGlyph(profile.icon, fallback = ArdiaSymbols.squareStack, size = 18.dp, tint = scheme.onSurfaceVariant)
                    },
                    selected = profile.syncId == current.syncId,
                    onClick = {
                        expanded = false
                        val from = profiles.indexOfFirst { it.syncId == current.syncId }
                        val to = profiles.indexOfFirst { it.syncId == profile.syncId }
                        animateToSpace(profile.syncId, if (to < from) -1 else 1, horizontal = false)
                    },
                )
            }
        }
    }
}

@Composable
private fun SpaceIconGlyph(raw: String?, fallback: ImageVector?, size: Dp, tint: Color) {
    val parsed = remember(raw) { parseSpaceIcon(raw) }
    val emoji = parsed.emoji
    if (emoji != null) {
        Text(emoji, style = MaterialType.bodyMedium, maxLines = 1)
        return
    }
    val vector = parsed.symbol?.let(ArdiaSymbols::named) ?: fallback ?: return
    Symbol(vector, size = size, tint = tint)
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun RecentlyClosedSheet(browser: Browser, onDismiss: () -> Unit) {
    val scheme = MaterialTheme.colorScheme
    val sheet = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val scope = rememberCoroutineScope()
    val closed = remember { browser.recentlyClosedTabs() }
    val reopen: (Tab) -> Unit = { tab ->
        scope.launch { sheet.hide() }.invokeOnCompletion {
            onDismiss()
            browser.reopenClosedTab(tab.id)
        }
    }
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = sheet, shape = Corners.top(Radius.panel), containerColor = scheme.surfaceContainerLow, contentWindowInsets = { sheetInsets() }) {
        val room = sheetRoom()
        Text(
            DeckMenuWords.recentlyClosed,
            modifier = Modifier.padding(start = 24.dp, end = 24.dp, bottom = 12.dp),
            style = MaterialType.titleMedium,
            color = scheme.onSurface,
        )
        if (closed.isEmpty()) {
            Text(
                DeckMenuWords.nothingClosed,
                modifier = Modifier.fillMaxWidth().padding(bottom = room).padding(horizontal = 24.dp, vertical = 32.dp),
                style = MaterialType.bodyMedium,
                color = scheme.onSurfaceVariant,
                textAlign = TextAlign.Center,
            )
        } else {
            LazyColumn(
                modifier = Modifier.fillMaxWidth().solidNavigationStrip(scheme.surfaceContainerLow).heightIn(max = 480.dp + room).padding(horizontal = 16.dp),
                contentPadding = PaddingValues(bottom = room),
                verticalArrangement = Arrangement.spacedBy(2.dp),
            ) {
                items(closed.size, key = { closed[it].id }) { index ->
                    ClosedTabRow(closed[index], segmentShape(index, closed.size)) { reopen(closed[index]) }
                }
            }
        }
    }
}

@Composable
private fun ClosedTabRow(tab: Tab, shape: Shape, onReopen: () -> Unit) {
    val scheme = MaterialTheme.colorScheme
    val title = tab.title.ifBlank { shownHost(tab.url).ifBlank { "Untitled Tab" } }
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clip(shape)
            .background(scheme.surfaceContainer)
            .clickable(onClickLabel = "Reopen", onClick = onReopen)
            .heightIn(min = 56.dp)
            .padding(horizontal = 16.dp, vertical = 8.dp)
            .semantics { contentDescription = "$title, ${shownHost(tab.url)}" },
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Favicon(tab.faviconUrl, tab.url, 24.dp, isPrivate = tab.isPrivate)
        Column(Modifier.weight(1f)) {
            Text(title, style = MaterialType.bodyLarge, color = scheme.onSurface, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(shownHost(tab.url), style = MaterialType.bodyMedium, color = scheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        Symbol(ArdiaSymbols.arrowUturnBackward, tint = scheme.onSurfaceVariant)
    }
}

@Composable
internal fun DeckEmpty(searching: Boolean, hasGroups: Boolean, incognito: Boolean, onArchive: () -> Unit, modifier: Modifier = Modifier) {
    val scheme = MaterialTheme.colorScheme
    Column(modifier, horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(if (searching) "No Results" else if (hasGroups) "All Groups Collapsed" else if (incognito) "No Incognito Tabs" else "No Open Tabs", style = MaterialType.titleLarge, color = scheme.onSurface, textAlign = TextAlign.Center)
        if (!searching && hasGroups) {
            Text("Open Tab Groups to expand a group.", style = MaterialType.bodyMedium, color = scheme.onSurfaceVariant, textAlign = TextAlign.Center)
        } else if (!searching) {
            Text("Tabs you open appear here. Inactive tabs move to the Archive.", style = MaterialType.bodyMedium, color = scheme.onSurfaceVariant, textAlign = TextAlign.Center)
            if (!incognito) TextButton(onClick = onArchive) { Text("Open Archive", style = MaterialType.labelLarge, color = scheme.primary) }
        }
    }
}
