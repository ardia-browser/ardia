package org.chromium.content_shell_apk;

import androidx.test.filters.SmallTest;

import com.ardia.browser.PageNavigation;

import org.chromium.base.ThreadUtils;
import org.chromium.base.test.BaseJUnit4ClassRunner;
import org.chromium.base.test.util.CriteriaHelper;
import org.chromium.base.test.util.UrlUtils;
import org.chromium.content_public.browser.WebContents;
import org.chromium.content_public.browser.test.util.TestCallbackHelperContainer;

import org.junit.Assert;
import org.junit.Rule;
import org.junit.Test;
import org.junit.runner.RunWith;

@RunWith(BaseJUnit4ClassRunner.class)
public class ArdiaNavigationTest {
    @Rule public ContentShellActivityTestRule rule = new ContentShellActivityTestRule();

    @Test
    @SmallTest
    public void testOneTab() throws Throwable {
        String first = UrlUtils.encodeHtmlDataUri("<title>First</title><article>Ardia</article>");
        String second = UrlUtils.encodeHtmlDataUri("<title>Second</title><section>Ardia</section>");
        ContentShellActivity activity = rule.launchContentShellWithUrl(first);
        rule.waitForActiveShellToBeDoneLoading();
        WebContents tab = rule.getWebContents();
        PageNavigation page = ThreadUtils.runOnUiThreadBlocking(
                () -> activity.getActiveShell().getPageNavigation());
        var finished = new TestCallbackHelperContainer(tab).getOnPageFinishedHelper();
        rule.runOnUiThread(() -> {
            Assert.assertEquals("First", tab.getTitle());
            Assert.assertFalse(page.goBack());
            Assert.assertFalse(page.goForward());
        });
        rule.handleBlockingCallbackAction(finished, () -> page.load(second));
        rule.runOnUiThread(() -> Assert.assertEquals("Second", tab.getTitle()));
        rule.runOnUiThread(() -> Assert.assertTrue(page.goBack()));
        CriteriaHelper.pollUiThread(() -> !tab.isLoading() && "First".equals(tab.getTitle()));
        rule.runOnUiThread(() -> Assert.assertTrue(page.goForward()));
        CriteriaHelper.pollUiThread(() -> !tab.isLoading() && "Second".equals(tab.getTitle()));
        rule.handleBlockingCallbackAction(finished, page::reload);
        rule.runOnUiThread(() -> {
            Assert.assertSame(tab, activity.getActiveWebContents());
            Assert.assertEquals("Second", tab.getTitle());
            Assert.assertFalse(page.goForward());
            page.stop();
        });
    }
}
