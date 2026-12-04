package com.mcrust.launcher

import android.os.Bundle
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.appcompat.app.AppCompatActivity
import java.io.File

/**
 * Android 壳：启动器的 Rust 后端以原生二进制形式随 APK 打包，
 * 启动后在本机 127.0.0.1:7410 提供界面；WebView 直接加载这个本地页面。
 */
class MainActivity : AppCompatActivity() {
    private var server: Process? = null
    private lateinit var web: WebView

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        web = WebView(this)
        web.settings.javaScriptEnabled = true
        web.settings.domStorageEnabled = true
        web.webViewClient = WebViewClient()
        setContentView(web)
        startLocalServer()
        web.loadUrl("http://127.0.0.1:7410/")
    }

    private fun startLocalServer() {
        // jniLibs 里的原生库在安装后位于 applicationInfo.nativeLibraryDir
        val libDir = File(applicationInfo.nativeLibraryDir)
        val bin = File(libDir, "libmcrs.so")
        if (bin.exists()) {
            server = ProcessBuilder(bin.absolutePath)
                .directory(filesDir)
                .redirectErrorStream(true)
                .start()
        }
    }

    override fun onDestroy() {
        server?.destroy()
        super.onDestroy()
    }
}
