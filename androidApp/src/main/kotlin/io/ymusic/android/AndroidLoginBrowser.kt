package io.ymusic.android

import android.annotation.SuppressLint
import android.graphics.Bitmap
import android.webkit.CookieManager
import android.webkit.WebChromeClient
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.viewinterop.AndroidView
import io.ymusic.ui.LoginWebViewState
import java.io.ByteArrayInputStream
import java.util.concurrent.atomic.AtomicBoolean

/**
 * The Android WebView used for YouTube sign-in, captcha clearing, and the embedded browser
 * (Google / Bing / Gmail). Cookies land in [CookieManager], which [WebViewCookieJar] wraps for
 * engine HTTP. Integrates [AndroidAdBlock] ported from desktopRust.
 */
@SuppressLint("SetJavaScriptEnabled")
@Composable
fun AndroidLoginBrowser(
    url: String,
    userAgent: String?,
    state: LoginWebViewState,
    onPageChanged: () -> Unit,
    modifier: Modifier,
) {
    val adBlockActive = remember(state) { AtomicBoolean(state.adBlockEnabled) }
    AndroidView(
        modifier = modifier,
        factory = { context ->
            adBlockActive.set(state.adBlockEnabled)
            val cookies = CookieManager.getInstance()
            cookies.setAcceptCookie(true)
            WebView(context).apply {
                cookies.setAcceptThirdPartyCookies(this, true)
                settings.javaScriptEnabled = true
                settings.domStorageEnabled = true
                if (userAgent != null) settings.userAgentString = userAgent
                webViewClient = object : WebViewClient() {
                    override fun shouldInterceptRequest(
                        view: WebView,
                        request: WebResourceRequest,
                    ): WebResourceResponse? {
                        if (adBlockActive.get() && AndroidAdBlock.isAdUrl(request.url?.toString())) {
                            view.post { state.blockedCount += 1 }
                            return WebResourceResponse("text/plain", "UTF-8", ByteArrayInputStream(ByteArray(0)))
                        }
                        return super.shouldInterceptRequest(view, request)
                    }

                    override fun shouldOverrideUrlLoading(
                        view: WebView,
                        request: WebResourceRequest,
                    ): Boolean {
                        if (request.isForMainFrame && adBlockActive.get() && AndroidAdBlock.isAdUrl(request.url?.toString())) {
                            state.blockedCount += 1
                            return true
                        }
                        return false
                    }

                    override fun onPageStarted(view: WebView, u: String?, favicon: Bitmap?) {
                        state.currentUrl = u
                        state.canGoBack = view.canGoBack()
                        state.canGoForward = view.canGoForward()
                        view.evaluateJavascript(AndroidAdBlock.buildInitScript(adBlockActive.get()), null)
                        onPageChanged()
                    }

                    override fun onPageFinished(view: WebView, u: String?) {
                        state.currentUrl = u
                        state.canGoBack = view.canGoBack()
                        state.canGoForward = view.canGoForward()
                        view.evaluateJavascript(AndroidAdBlock.buildInitScript(adBlockActive.get()), null)
                        // Persist the WebView cookie store so the engine jar (same CookieManager)
                        // sees the sign-in cookies immediately on the next gate poll.
                        cookies.flush()
                        onPageChanged()
                    }
                }
                webChromeClient = object : WebChromeClient() {
                    override fun onProgressChanged(view: WebView, newProgress: Int) {
                        state.progress = newProgress / 100f
                    }

                    override fun onReceivedTitle(view: WebView, title: String?) {
                        state.title = title
                    }
                }
                state.back = { if (canGoBack()) goBack() }
                state.goForward = { if (canGoForward()) goForward() }
                state.reload = { reload() }
                state.loadUrl = { nextUrl -> loadUrl(nextUrl) }
                loadUrl(url)
            }
        },
        update = { webView ->
            val enabled = state.adBlockEnabled
            adBlockActive.set(enabled)
            webView.evaluateJavascript("window.__ymAdBlockEnabled = $enabled;", null)
        },
    )
}
