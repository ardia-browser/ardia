package com.ardia.browser;

import org.chromium.content_public.browser.LoadUrlParams;
import org.chromium.content_public.browser.NavigationController;
import org.chromium.content_public.browser.WebContents;

public final class ChromiumNavigation implements PageNavigation {
    private final WebContents contents;

    public ChromiumNavigation(WebContents contents) {
        this.contents = contents;
    }

    @Override
    public void load(String url) {
        if (!contents.isDestroyed()) contents.getNavigationController().loadUrl(new LoadUrlParams(url));
    }

    @Override
    public void reload() {
        if (!contents.isDestroyed()) contents.getNavigationController().reload(true);
    }

    @Override
    public void stop() {
        if (!contents.isDestroyed()) contents.stop();
    }

    @Override
    public boolean goBack() {
        if (contents.isDestroyed()) return false;
        NavigationController history = contents.getNavigationController();
        if (!history.canGoBack()) return false;
        history.goBack();
        return true;
    }

    @Override
    public boolean goForward() {
        if (contents.isDestroyed()) return false;
        NavigationController history = contents.getNavigationController();
        if (!history.canGoForward()) return false;
        history.goForward();
        return true;
    }
}
