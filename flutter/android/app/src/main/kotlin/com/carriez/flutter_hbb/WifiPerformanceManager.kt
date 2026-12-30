package com.carriez.flutter_hbb

import android.content.Context
import android.net.wifi.WifiManager
import android.os.Build
import android.util.Log

class WifiPerformanceManager(private val appContext: Context) {
    private val logTag = "WifiPerfManager"
    private var wifiLock: WifiManager.WifiLock? = null

    @Synchronized
    fun setLowLatency(enabled: Boolean): Boolean {
        if (!enabled) {
            release()
            return false
        }
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) {
            return false
        }
        if (wifiLock?.isHeld == true) {
            return true
        }
        return try {
            val wifiManager = appContext.getSystemService(Context.WIFI_SERVICE) as? WifiManager
                ?: return false
            val lock = wifiManager.createWifiLock(
                WifiManager.WIFI_MODE_FULL_LOW_LATENCY,
                "RustDesk:LowLatency"
            )
            lock.setReferenceCounted(false)
            lock.acquire()
            wifiLock = lock
            Log.i(logTag, "Acquired WIFI_MODE_FULL_LOW_LATENCY lock")
            true
        } catch (e: Throwable) {
            Log.w(logTag, "Failed to acquire Wi-Fi low latency lock: ${e.message}")
            false
        }
    }

    @Synchronized
    fun release() {
        val lock = wifiLock ?: return
        wifiLock = null
        try {
            if (lock.isHeld) {
                lock.release()
                Log.i(logTag, "Released WIFI_MODE_FULL_LOW_LATENCY lock")
            }
        } catch (e: Throwable) {
            Log.w(logTag, "Failed to release Wi-Fi low latency lock: ${e.message}")
        }
    }
}
