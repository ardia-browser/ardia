package com.ardia.browser;

public interface PageNavigation {
    void load(String url);
    void reload();
    void stop();
    boolean goBack();
    boolean goForward();
}
