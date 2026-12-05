// The app's display name. Keep in sync with APP_NAME in src-tauri/src/app.rs.
export const APP_NAME = 'Romulus'

/** Running as the Android app (otherwise the Deck/desktop build). */
export const ANDROID = typeof navigator !== 'undefined' && /Android/i.test(navigator.userAgent)

/** What messages call this device: "On this Deck", "On this device". */
export const DEVICE = ANDROID ? 'device' : 'Deck'
