package dev.dioxus.main

import android.annotation.SuppressLint
import android.content.res.Configuration
import android.os.Bundle
import android.webkit.WebView
import androidx.activity.OnBackPressedCallback
import kotlin.system.exitProcess

typealias BuildConfig = org.relaychat.app.BuildConfig

class MainActivity : WryActivity() {
    private var page: WebView? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // Back closes what is open. When nothing is left, the app goes to the background.
        onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
            override fun handleOnBackPressed() {
                val page = page
                if (page == null) moveTaskToBack(true)
                else page.evaluateJavascript("relay_back()") { if (it != "true") moveTaskToBack(true) }
            }
        })
    }

    override fun onWebViewCreate(webView: WebView) { page = webView }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        // A web view looks at the size of letters only when it starts.
        page?.settings?.textZoom = (newConfig.fontScale * 100).toInt()
        page?.evaluateJavascript("dispatchEvent(new Event('relay-look'))", null)
    }

    /** The Rust program starts once per process, so without its window the process has to end, too. */
    @SuppressLint("MissingSuperCall")
    override fun onDestroy() { exitProcess(0) }
}
