package com.ardia.android.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Snackbar
import androidx.compose.material3.SnackbarDuration
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.SnackbarResult
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.ardia.android.browse.Browser
import com.ardia.android.browse.LibrarySection
import com.ardia.android.browse.TabGroupWords
import com.ardia.android.browse.addToTabGroup
import com.ardia.android.browse.removeFromTabGroups
import com.ardia.android.browse.tidyTabs
import com.ardia.android.browse.undoTidy
import com.ardia.android.browse.closeDuplicateTabs
import com.ardia.android.browse.duplicateTabIds
import com.ardia.android.browse.recentlyClosedTabs
import com.ardia.android.browse.reopenClosedTab
import com.ardia.android.browse.Surface
import com.ardia.android.browse.restoreClosedTabs
import com.ardia.android.theme.MaterialType
import com.ardia.design.ArdiaSymbols
import com.ardia.design.Corners
import com.ardia.design.Radius
import com.ardia.mobile.DeviceKind
import com.ardia.mobile.Tab
import com.ardia.mobile.TabAction
import com.ardia.mobile.TabGroup
import com.ardia.mobile.ViewDevice
import com.ardia.mobile.ViewProfile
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

    fun movedToSpaceGroupFailed(name: String): String = "Moved to $name, but couldn’t remove from group"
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
    val tabSpaceId = tab.spaceId?.takeIf { id -> profiles.any { it.syncId == id } }
        ?: profiles.firstOrNull { it.isDefault }?.syncId
        ?: currentSpaceId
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

internal enum class MoveToSpaceResult { Failed, Moved, MovedButGroupRemovalFailed }

internal fun moveTabToSpaceResult(moved: Boolean, groupRemoval: Boolean?): MoveToSpaceResult {
    if (!moved) return MoveToSpaceResult.Failed
    return if (groupRemoval == null) MoveToSpaceResult.MovedButGroupRemovalFailed else MoveToSpaceResult.Moved
}

internal fun moveTabToSpaceNotice(result: MoveToSpaceResult, targetName: String): String? = when (result) {
    MoveToSpaceResult.Failed -> null
    MoveToSpaceResult.Moved -> DeckMenuWords.movedToSpace(targetName)
    MoveToSpaceResult.MovedButGroupRemovalFailed -> DeckMenuWords.movedToSpaceGroupFailed(targetName)
}

internal fun acceptsSpaceMove(targetId: String, profiles: List<ViewProfile>, known: List<String>): Boolean =
    targetId.isNotBlank() && profiles.any { it.syncId == targetId } && (known.isEmpty() || targetId in known)

internal fun moveTabToSpace(browser: Browser, tab: Tab, target: ViewProfile, profiles: List<ViewProfile>): Boolean {
    if (tab.isPrivate || !acceptsSpaceMove(target.syncId, profiles, browser.store.snapshot.value.spaces.known)) return false
    val change = browser.store.apply(TabAction.MoveToSpace(tab.id, target.syncId))
    val moved = change?.upserted?.any { it.id == tab.id && it.spaceId == target.syncId } == true
    if (!moved) return false
    val groupRemoval = browser.store.attemptGroups { it.removeTabs(listOf(tab.id)) }
    val result = moveTabToSpaceResult(moved = true, groupRemoval = groupRemoval)
    moveTabToSpaceNotice(result, target.name)?.let(browser::notice)
    return result == MoveToSpaceResult.Moved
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
    val sync = rememberAndroidSync()
    val syncState = syncStateOf(sync)
    val syncEnabled = syncState?.isEnabled == true
    val view = syncedView(syncState)
    val profiles = view?.profiles.orEmpty()
    val currentSpaceId = shownProfile(view, snapshot.spaces)?.syncId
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
            SendToDevice.send(browser, targets.sync, targets.app.scope, tab, tab.url, tab.title.ifBlank { tab.url }, device, targets.profileId)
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
                            val icon = space.icon?.takeIf { it.isNotBlank() }?.let(ArdiaSymbols::named) ?: ArdiaSymbols.squareStack
                            Symbol(icon, size = 18.dp, tint = scheme.onSurfaceVariant)
                        },
                        onClick = {
                            onDismiss()
                            moveTabToSpace(browser, tab, space, syncedView(sync?.state?.value)?.profiles.orEmpty())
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
internal fun DeckTopBar(browser: Browser, incognito: Boolean, miniPlayer: MiniPlayerView, groups: List<TabGroup>, tabIds: List<String>, onRenameGroup: (TabGroup) -> Unit) {
    val scheme = MaterialTheme.colorScheme
    val scope = rememberCoroutineScope()
    val undo = remember { SnackbarHostState() }
    val snapshot by browser.snapshot.collectAsState()
    var menu by remember { mutableStateOf(false) }
    var closedSheet by remember { mutableStateOf(false) }
    var groupsSheet by remember { mutableStateOf(false) }
    LaunchedEffect(groups.isEmpty()) { if (groups.isEmpty()) groupsSheet = false }
    val duplicates = remember(snapshot, menu) { if (menu && !incognito) browser.duplicateTabIds().size else 0 }
    val navigation = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
    Box(Modifier.fillMaxSize()) {
        Row(
            Modifier
                .fillMaxWidth()
                .windowInsetsPadding(WindowInsets.statusBars)
                .height(Bar.touchTarget)
                .padding(horizontal = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                if (incognito) "Incognito" else "Tabs",
                modifier = Modifier.weight(1f).padding(horizontal = 12.dp),
                style = MaterialType.titleMedium,
                color = scheme.onSurface,
                maxLines = 1,
            )
            Box {
                BarIconButton(ArdiaSymbols.ellipsis, "More", { menu = true }, modifier = Modifier.graphicsLayer { rotationZ = 90f })
                ExpressiveMenu(expanded = menu, onDismissRequest = { menu = false }) {
                    if (tabIds.size > 1) {
                        menuItem(text = { Text(TabGroupWords.tidyTabs) }, leadingIcon = { Symbol(ArdiaSymbols.sparkles) }, onClick = {
                            menu = false
                            val grouped = browser.tidyTabs(tabIds)
                            scope.launch {
                                undo.currentSnackbarData?.dismiss()
                                if (grouped == null) {
                                    undo.showSnackbar(TabGroupWords.tidyFailed)
                                } else if (grouped.isEmpty()) {
                                    undo.showSnackbar(TabGroupWords.nothingToTidy)
                                } else {
                                    val result = undo.showSnackbar(TabGroupWords.grouped(grouped.size), DeckMenuWords.undo, duration = SnackbarDuration.Long)
                                    if (result == SnackbarResult.ActionPerformed) browser.undoTidy(grouped)
                                }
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
                                    scope.launch {
                                        undo.currentSnackbarData?.dismiss()
                                        val result = undo.showSnackbar(DeckMenuWords.closedDuplicates(closed.size), DeckMenuWords.undo, duration = SnackbarDuration.Long)
                                        if (result == SnackbarResult.ActionPerformed) browser.restoreClosedTabs(closed)
                                    }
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
        SnackbarHost(
            hostState = undo,
            modifier = Modifier.align(Alignment.BottomCenter).padding(start = 16.dp, end = 16.dp, bottom = navigation + Bar.inset + Bar.height + 12.dp + miniPlayerRoom(miniPlayer, Surface.Deck, false)),
        ) { Snackbar(it) }
    }
    if (closedSheet) {
        RecentlyClosedSheet(browser, onDismiss = { closedSheet = false })
    }
    if (groupsSheet && groups.isNotEmpty()) {
        TabGroupsSheet(browser, groups, onRename = { groupsSheet = false; onRenameGroup(it) }, onDismiss = { groupsSheet = false })
    }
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
