package io.github.jackhiles.romulus.host

import android.Manifest
import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.Intent
import android.content.pm.ActivityInfo
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.provider.Settings
import android.webkit.MimeTypeMap
import android.webkit.WebView
import androidx.activity.OnBackPressedCallback
import androidx.appcompat.app.AppCompatActivity
import androidx.core.app.ActivityCompat
import androidx.core.content.ContextCompat
import androidx.core.content.FileProvider
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.io.File

@InvokeArg
class PathArgs {
  lateinit var path: String
  var mime: String? = null
}

@TauriPlugin
class HostPlugin(private val activity: Activity) : Plugin(activity) {
  private val authority get() = activity.packageName + ".romulus.files"

  /** Landscape, without status and navigation bars (a swipe shows them briefly): the
   *  UI is laid out for a handheld's screen. */
  private fun fullscreen() {
    activity.runOnUiThread {
      activity.requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
      val window = activity.window
      WindowCompat.getInsetsController(window, window.decorView).apply {
        systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
        hide(WindowInsetsCompat.Type.systemBars())
      }
    }
  }

  override fun onResume() {
    fullscreen()
  }

  override fun load(webView: WebView) {
    fullscreen()
    // Back (the system gesture, or a controller's B when the web view does not take it)
    // goes to the UI's screen stack instead of closing the app. Registered after Tauri's
    // own handler, so it runs first.
    activity.runOnUiThread {
      (activity as AppCompatActivity).onBackPressedDispatcher.addCallback(
        activity,
        object : OnBackPressedCallback(true) {
          override fun handleOnBackPressed() {
            webView.evaluateJavascript("window.__romulusBack && window.__romulusBack()", null)
          }
        })
    }
  }

  private fun storageGranted(): Boolean =
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
      Environment.isExternalStorageManager()
    } else {
      ContextCompat.checkSelfPermission(activity, Manifest.permission.WRITE_EXTERNAL_STORAGE) ==
        PackageManager.PERMISSION_GRANTED
    }

  @Command
  fun storageAccess(invoke: Invoke) {
    val ret = JSObject()
    ret.put("granted", storageGranted())
    ret.put("root", Environment.getExternalStorageDirectory().absolutePath)
    invoke.resolve(ret)
  }

  @Command
  fun requestStorageAccess(invoke: Invoke) {
    try {
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
        val intent = Intent(
          Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION,
          Uri.parse("package:" + activity.packageName))
        try {
          activity.startActivity(intent)
        } catch (e: ActivityNotFoundException) {
          activity.startActivity(Intent(Settings.ACTION_MANAGE_ALL_FILES_ACCESS_PERMISSION))
        }
      } else {
        ActivityCompat.requestPermissions(
          activity,
          arrayOf(
            Manifest.permission.READ_EXTERNAL_STORAGE,
            Manifest.permission.WRITE_EXTERNAL_STORAGE),
          7301)
      }
      invoke.resolve(JSObject())
    } catch (e: Exception) {
      invoke.reject("Could not open the permission settings: ${e.message}")
    }
  }

  private fun mimeFor(file: File, given: String?): String {
    if (!given.isNullOrEmpty()) return given
    val ext = file.extension.lowercase()
    return MimeTypeMap.getSingleton().getMimeTypeFromExtension(ext) ?: "application/octet-stream"
  }

  @Command
  fun openFile(invoke: Invoke) {
    val args = invoke.parseArgs(PathArgs::class.java)
    val file = File(args.path)
    if (!file.exists()) {
      invoke.reject("The game's file is missing")
      return
    }
    try {
      val uri = FileProvider.getUriForFile(activity, authority, file)
      val view = Intent(Intent.ACTION_VIEW).apply {
        setDataAndType(uri, mimeFor(file, args.mime))
        addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION)
      }
      activity.startActivity(Intent.createChooser(view, "Play with"))
      invoke.resolve(JSObject())
    } catch (e: ActivityNotFoundException) {
      invoke.reject("No app on this device opens .${file.extension} files; install an emulator")
    } catch (e: Exception) {
      invoke.reject("Could not open the game: ${e.message}")
    }
  }

  @Command
  fun installApk(invoke: Invoke) {
    val args = invoke.parseArgs(PathArgs::class.java)
    val ret = JSObject()
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O &&
      !activity.packageManager.canRequestPackageInstalls()) {
      try {
        activity.startActivity(Intent(
          Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
          Uri.parse("package:" + activity.packageName)))
      } catch (e: Exception) {
        invoke.reject("Allow Romulus to install apps in Android's settings, then try again")
        return
      }
      ret.put("needsPermission", true)
      invoke.resolve(ret)
      return
    }
    try {
      val uri = FileProvider.getUriForFile(activity, authority, File(args.path))
      val intent = Intent(Intent.ACTION_VIEW).apply {
        setDataAndType(uri, "application/vnd.android.package-archive")
        addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
      }
      activity.startActivity(intent)
      ret.put("needsPermission", false)
      invoke.resolve(ret)
    } catch (e: Exception) {
      invoke.reject("Could not start the installer: ${e.message}")
    }
  }
}
