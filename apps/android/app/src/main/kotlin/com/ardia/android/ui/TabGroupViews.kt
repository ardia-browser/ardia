package com.ardia.android.ui

import androidx.compose.animation.AnimatedVisibilityScope
import androidx.compose.animation.ExperimentalSharedTransitionApi
import androidx.compose.animation.SharedTransitionScope
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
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
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.zIndex
import com.ardia.android.browse.Browser
import com.ardia.android.browse.TabGroupLayout
import com.ardia.android.browse.TabGroupWords
import com.ardia.android.browse.createTabGroup
import com.ardia.android.browse.parseTone
import com.ardia.android.browse.renameTabGroup
import com.ardia.android.browse.setTabGroupCollapsed
import com.ardia.android.browse.ungroupTabGroup
import com.ardia.android.theme.MaterialType
import com.ardia.design.ArdiaSymbols
import com.ardia.design.Corners
import com.ardia.design.Radius
import com.ardia.mobile.Tab
import com.ardia.mobile.TabGroup

sealed interface GroupNaming {
    val initial: String

    data class Create(val tabId: String, override val initial: String) : GroupNaming

    data class Rename(val groupId: String, override val initial: String) : GroupNaming

    companion object {
        fun creating(tab: Tab): GroupNaming = Create(tab.id, TabGroupLayout.suggestedName(shownHost(tab.url)))
    }
}

@Composable
internal fun GroupNameDialog(browser: Browser, naming: GroupNaming, incognito: Boolean, onDismiss: () -> Unit) {
    var name by remember(naming) { mutableStateOf(naming.initial) }
    var failed by remember(naming) { mutableStateOf(false) }
    val creating = naming is GroupNaming.Create
    val confirm = {
        val trimmed = name.trim()
        val done = when (naming) {
            is GroupNaming.Create -> browser.createTabGroup(trimmed.ifEmpty { naming.initial }, listOf(naming.tabId))
            is GroupNaming.Rename -> {
                if (trimmed.isNotEmpty()) browser.renameTabGroup(naming.groupId, trimmed)
                true
            }
        }
        failed = !done
        if (done) onDismiss()
    }
    AlertDialog(
        onDismissRequest = onDismiss,
        shape = Corners.panel,
        title = { Text(if (creating) TabGroupWords.newGroup else TabGroupWords.renameTitle, style = MaterialType.titleLarge) },
        text = {
            NoPersonalizedLearning(incognito) {
                OutlinedTextField(
                    value = name,
                    onValueChange = { name = it; failed = false },
                    modifier = Modifier.fillMaxWidth(),
                    singleLine = true,
                    shape = Corners.field,
                    label = { Text(TabGroupWords.name) },
                    isError = failed,
                    supportingText = if (failed) {
                        { Text(TabGroupWords.createFailed) }
                    } else {
                        null
                    },
                )
            }
        },
        confirmButton = {
            TextButton(onClick = confirm, enabled = creating || name.isNotBlank()) {
                Text(if (creating) TabGroupWords.create else TabGroupWords.save)
            }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text(TabGroupWords.cancel) } },
    )
}

@Composable
internal fun GroupBadge(name: String, modifier: Modifier = Modifier) {
    val scheme = MaterialTheme.colorScheme
    Row(
        modifier
            .padding(10.dp)
            .clip(Corners.pill)
            .background(scheme.surfaceContainerHighest.copy(alpha = 0.92f))
            .padding(horizontal = 8.dp, vertical = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        Symbol(ArdiaSymbols.squareStack, size = 12.dp, tint = scheme.onSurfaceVariant)
        Text(name, style = MaterialType.labelSmall, color = scheme.onSurface, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun TabGroupsSheet(browser: Browser, groups: List<TabGroup>, onRename: (TabGroup) -> Unit, onDismiss: () -> Unit) {
    val scheme = MaterialTheme.colorScheme
    val sheet = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = sheet, shape = Corners.top(Radius.panel), containerColor = scheme.surfaceContainerLow, contentWindowInsets = { sheetInsets() }) {
        val room = sheetRoom()
        Text(
            TabGroupWords.tabGroups,
            modifier = Modifier.padding(start = 24.dp, end = 24.dp, bottom = 12.dp),
            style = MaterialType.titleMedium,
            color = scheme.onSurface,
        )
        LazyColumn(
            modifier = Modifier.fillMaxWidth().solidNavigationStrip(scheme.surfaceContainerLow).heightIn(max = 480.dp + room).padding(horizontal = 16.dp),
            contentPadding = PaddingValues(bottom = room),
            verticalArrangement = Arrangement.spacedBy(2.dp),
        ) {
            items(groups.size, key = { groups[it].id }) { index ->
                TabGroupRow(browser, groups[index], segmentShape(index, groups.size), onRename)
            }
        }
    }
}

@Composable
private fun TabGroupRow(browser: Browser, group: TabGroup, shape: Shape, onRename: (TabGroup) -> Unit) {
    val scheme = MaterialTheme.colorScheme
    Column(
        Modifier
            .fillMaxWidth()
            .clip(shape)
            .background(scheme.surfaceContainer)
            .padding(start = 16.dp, end = 8.dp, top = 8.dp, bottom = 4.dp),
    ) {
        Row(
            Modifier
                .fillMaxWidth()
                .heightIn(min = 48.dp)
                .clip(Corners.field)
                .clickable(onClickLabel = if (group.collapsed) TabGroupWords.expand else TabGroupWords.collapse) {
                    browser.setTabGroupCollapsed(group.id, !group.collapsed)
                }
                .semantics {
                    contentDescription = "${group.name}, ${TabGroupWords.tabCount(group.tabIds.size)}"
                    stateDescription = if (group.collapsed) "Collapsed" else "Expanded"
                },
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Symbol(if (group.collapsed) ArdiaSymbols.chevronRight else ArdiaSymbols.chevronDown, tint = scheme.onSurfaceVariant)
            Column(Modifier.weight(1f)) {
                Text(group.name, style = MaterialType.bodyLarge, color = scheme.onSurface, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text(TabGroupWords.tabCount(group.tabIds.size), style = MaterialType.bodyMedium, color = scheme.onSurfaceVariant, maxLines = 1)
            }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
            TextButton(onClick = { browser.setTabGroupCollapsed(group.id, !group.collapsed) }) {
                Text(if (group.collapsed) TabGroupWords.expand else TabGroupWords.collapse, style = MaterialType.labelLarge, color = scheme.primary)
            }
            TextButton(onClick = { onRename(group) }) {
                Text(TabGroupWords.rename, style = MaterialType.labelLarge, color = scheme.primary)
            }
            TextButton(onClick = { browser.ungroupTabGroup(group.id) }) {
                Text(TabGroupWords.ungroup, style = MaterialType.labelLarge, color = scheme.primary)
            }
        }
    }
}

@OptIn(ExperimentalSharedTransitionApi::class)
@Composable
internal fun DeckGroupsGrid(
    browser: Browser,
    groups: List<TabGroup>,
    tabsById: Map<String, Tab>,
    grid: TabGridGeometry,
    topPadding: Dp,
    bottomPadding: Dp,
    pictureRevision: Long,
    sharedTransitionScope: SharedTransitionScope,
    animatedVisibilityScope: AnimatedVisibilityScope,
    onOpenGroup: (TabGroup) -> Unit,
    onRenameGroup: (TabGroup) -> Unit,
    onUngroup: (TabGroup) -> Unit,
    onCloseGroup: (TabGroup) -> Unit,
) {
    val rows = remember(groups) { groups.chunked(2) }
    val scroll = rememberScrollState()
    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(scroll)
            .padding(
                start = grid.side.dp,
                end = grid.side.dp,
                top = topPadding,
                bottom = bottomPadding,
            ),
        verticalArrangement = Arrangement.spacedBy(20.dp),
    ) {
        rows.forEach { row ->
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(TabGridGeometry.SPACING.dp),
            ) {
                row.forEach { group ->
                    val members = group.tabIds.mapNotNull { tabsById[it] }
                    DeckGroupCard(
                        browser = browser,
                        group = group,
                        tabs = members,
                        cardWidth = grid.columnWidth.dp,
                        cardHeight = grid.faceHeight.dp,
                        corner = grid.corner.dp,
                        pictureRevision = pictureRevision,
                        sharedTransitionScope = sharedTransitionScope,
                        animatedVisibilityScope = animatedVisibilityScope,
                        onOpen = { onOpenGroup(group) },
                        onRename = { onRenameGroup(group) },
                        onUngroup = { onUngroup(group) },
                        onCloseAll = { onCloseGroup(group) },
                    )
                }
                if (row.size == 1) {
                    Box(Modifier.width(grid.columnWidth.dp))
                }
            }
        }
    }
}

@OptIn(ExperimentalFoundationApi::class, ExperimentalSharedTransitionApi::class)
@Composable
private fun DeckGroupCard(
    browser: Browser,
    group: TabGroup,
    tabs: List<Tab>,
    cardWidth: Dp,
    cardHeight: Dp,
    corner: Dp,
    pictureRevision: Long,
    sharedTransitionScope: SharedTransitionScope,
    animatedVisibilityScope: AnimatedVisibilityScope,
    onOpen: () -> Unit,
    onRename: () -> Unit,
    onUngroup: () -> Unit,
    onCloseAll: () -> Unit,
) {
    val scheme = MaterialTheme.colorScheme
    val haptics = LocalHapticFeedback.current
    var menu by remember(group.id) { mutableStateOf(false) }
    val stacked = remember(tabs) { tabs.takeLast(3) }
    val count = stacked.size
    val stackLead = 24.dp
    val peekStep = 12.dp
    val faceWidth = (cardWidth - stackLead).coerceAtLeast(80.dp)
    val ratio = faceWidth.value / cardWidth.value.coerceAtLeast(1f)
    val faceHeight = (cardHeight.value * ratio).dp
    val cardCorner = (corner.value * ratio).dp
    val totalLead = peekStep * (count - 1).coerceAtLeast(0)
    val centerShift = (stackLead - totalLead) / 2
    Box {
        Column(
            modifier = Modifier
                .width(cardWidth)
                .clip(Corners.of(cardCorner))
                .combinedClickable(
                    onClick = onOpen,
                    onLongClick = {
                        haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                        menu = true
                    },
                )
                .semantics {
                    contentDescription = "${group.name}, ${TabGroupWords.tabCount(group.tabIds.size)}"
                },
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Box(
                modifier = Modifier.width(cardWidth).height(faceHeight),
                contentAlignment = Alignment.CenterEnd,
            ) {
                stacked.forEachIndexed { index, tab ->
                    val depth = count - 1 - index
                    val scale = 1f - depth * 0.06f
                    val scaledWidth = (faceWidth.value * scale).dp
                    val scaledHeight = (faceHeight.value * scale).dp
                    val scaledCorner = (cardCorner.value * scale).dp
                    val trailing = peekStep * depth + centerShift + (faceWidth - scaledWidth)
                    val shape = Corners.of(scaledCorner)
                    var picture by remember(tab.id) { mutableStateOf<ImageBitmap?>(browser.pictures.cached(tab.id)) }
                    LaunchedEffect(tab.snapshotFile, pictureRevision) {
                        picture = browser.pictures.load(tab.id, tab.snapshotFile) ?: picture
                    }
                    val title = tab.title.ifBlank { shownHost(tab.url).ifBlank { "Untitled Tab" } }
                    val tone = parseTone(tab.themeColor)?.let { Color(it) }
                    with(sharedTransitionScope) {
                        Box(
                            modifier = Modifier
                                .padding(end = trailing)
                                .size(scaledWidth, scaledHeight)
                                .zIndex(index.toFloat())
                                .sharedElement(
                                    sharedContentState = rememberSharedContentState(key = "deck-tab-${tab.id}"),
                                    animatedVisibilityScope = animatedVisibilityScope,
                                    boundsTransform = { _, _ ->
                                        androidx.compose.animation.core.spring(
                                            dampingRatio = androidx.compose.animation.core.Spring.DampingRatioNoBouncy,
                                            stiffness = androidx.compose.animation.core.Spring.StiffnessMedium,
                                        )
                                    },
                                )
                                .graphicsLayer {
                                    shadowElevation = (if (depth == 0) 8.dp else 4.dp).toPx()
                                    this.shape = shape
                                    clip = true
                                }
                                .border(0.5.dp, scheme.onSurface.copy(alpha = 0.08f), shape),
                        ) {
                            val bmp = picture
                            if (bmp != null) {
                                Image(bmp, contentDescription = null, contentScale = ContentScale.Crop, modifier = Modifier.fillMaxSize())
                            } else {
                                TabFace(tab, title, tone)
                            }
                            if (depth > 0) {
                                Box(Modifier.fillMaxSize().background(Color.Black.copy(alpha = depth * 0.07f)))
                            }
                        }
                    }
                }
            }
            Column(Modifier.padding(horizontal = 4.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text(group.name, style = MaterialType.titleSmall, color = scheme.onSurface, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text(TabGroupWords.tabCount(group.tabIds.size), style = MaterialType.bodySmall, color = scheme.onSurfaceVariant, maxLines = 1)
            }
        }
        ExpressiveMenu(expanded = menu, onDismissRequest = { menu = false }) {
            menuItem(text = { Text(TabGroupWords.rename) }, leadingIcon = { Symbol(ArdiaSymbols.characterCursorIbeam) }, onClick = { menu = false; onRename() })
            menuItem(text = { Text(TabGroupWords.ungroup) }, leadingIcon = { Symbol(ArdiaSymbols.squareStack) }, onClick = { menu = false; onUngroup() })
            nextGroup()
            menuItem(
                text = { Text("Close All Tabs", color = scheme.error) },
                leadingIcon = { Symbol(ArdiaSymbols.xmark, tint = scheme.error) },
                onClick = { menu = false; onCloseAll() },
            )
        }
    }
}
