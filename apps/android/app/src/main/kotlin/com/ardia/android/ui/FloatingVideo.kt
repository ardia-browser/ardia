package com.ardia.android.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import com.ardia.android.browse.Browser
import com.ardia.browser.Page
import com.ardia.design.ArdiaSymbols
import com.ardia.design.Corners
import com.ardia.phone.PageFrame

internal object FloatVideoScript {
    const val scrollPlayingVideo =
        "(()=>{const out=[];const seen=new Set();const stack=[document];while(stack.length){const d=stack.pop();if(!d||seen.has(d))continue;seen.add(d);try{out.push(...d.querySelectorAll('video'));d.querySelectorAll('iframe,frame').forEach(f=>{try{if(f.contentDocument)stack.push(f.contentDocument)}catch(e){}})}catch(e){}}const v=out.find(v=>!v.paused&&!v.ended)||out[0];if(!v)return 'none';v.scrollIntoView({block:'center'});return 'ok';})()"
}

@Composable
fun FloatingVideoOverlay(browser: Browser, selectedId: String?) {
    val floatingId by browser.floatingPageId.collectAsState()
    val peek by browser.peek.collectAsState()
    val id = floatingId ?: return
    if (id == selectedId || peek != null) return
    val page = remember(id) { browser.engine.existing(id) } ?: return
    FloatingVideoCard(browser, page)
}

@Composable
private fun FloatingVideoCard(browser: Browser, page: Page) {
    val view by page.view.collectAsState()
    LaunchedEffect(page.id, view) {
        if (view != null) page.evaluate(FloatVideoScript.scrollPlayingVideo)
    }
    val media by browser.nowPlaying.shelf.collectAsState()
    val item = media[page.id]
    val configuration = LocalConfiguration.current
    val width = minOf(256.dp, (configuration.screenWidthDp - 16).dp)
    val height = width * 9f / 16f
    val shape = Corners.tile
    val topInset = WindowInsets.statusBars.asPaddingValues().calculateTopPadding()
    Box(
        Modifier
            .padding(start = 8.dp, top = topInset + 8.dp)
            .size(width, height)
            .lifted(8.dp, shape)
            .clip(shape)
            .background(Color.Black),
    ) {
        AndroidView(
            factory = { context ->
                PageFrame(context).apply {
                    pullToRefresh = false
                    swipeMode = "off"
                }
            },
            update = { frame ->
                frame.page = page
                frame.show(view)
            },
            onRelease = { frame -> frame.release() },
            modifier = Modifier.fillMaxSize(),
        )
        FloatControl(
            symbol = ArdiaSymbols.xmark,
            label = "Close Video",
            modifier = Modifier.align(Alignment.TopStart),
        ) { browser.closeFloat() }
        FloatControl(
            symbol = ArdiaSymbols.pipEnter,
            label = "Return to Tab",
            modifier = Modifier.align(Alignment.TopEnd),
        ) { browser.returnFromFloat() }
        item?.let { current ->
            FloatControl(
                symbol = if (current.playing) ArdiaSymbols.pauseFill else ArdiaSymbols.playFill,
                label = if (current.playing) "Pause" else "Play",
                modifier = Modifier.align(Alignment.BottomStart),
            ) { browser.nowPlaying.togglePlayback(current) }
        }
    }
}

@Composable
private fun FloatControl(symbol: androidx.compose.ui.graphics.vector.ImageVector, label: String, modifier: Modifier, onClick: () -> Unit) {
    Box(
        modifier
            .padding(6.dp)
            .size(36.dp)
            .clip(CircleShape)
            .background(Color.Black.copy(alpha = 0.45f))
            .clickable(onClick = onClick)
            .semantics { contentDescription = label },
        contentAlignment = Alignment.Center,
    ) {
        Symbol(symbol, size = 18.dp, tint = Color.White)
    }
}
