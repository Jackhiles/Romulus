// Loaded into KWin (Plasma 6) by Romulus to use a second display. Two copies can run:
//  - while browsing: Romulus on the device's own screen, its "top screen" on the big one;
//  - while a game runs: the game on one display, its second screen (Wii U GamePad, 3DS
//    touch screen) or Romulus on the other. Romulus goes back where it was when the
//    game's windows are gone.
(function () {
  const SWAP = __SWAP__
  const ROMULUS_PID = __PID__
  const BROWSING = __BROWSING__
  // A DS game: one window with both screens, one above the other.
  const SPLIT = __SPLIT__
  const EMULATORS = /retroarch|azahar|citra|cemu|dolphin-emu|pcsx2|duckstation|ppsspp|rpcs3|eden|lichii|melonds|xemu|vita3k|primehack|mame/i
  // Azahar calls its second window just "Azahar" or "... | Secondary Window".
  const SECOND_WINDOW = /gamepad view|secondary window|^azahar$/i
  // Vita3K's list of games ("Vita3K v0.2.1 ..."), open behind the game's own window.
  const LIBRARY = /^vita3k\b/i
  const TOP_SCREEN = /top screen$/i

  const order = workspace.screenOrder && workspace.screenOrder.length ? workspace.screenOrder : workspace.screens
  if (order.length < 2) return
  // The device's own screen (the Deck's, with touch) is the second one; else the display
  // that isn't the main one.
  let second = null
  for (let i = 0; i < order.length; i++) if (!second && /^(eDP|LVDS|DSI)/i.test(order[i].name)) second = order[i]
  if (!second) second = order[1]
  let main = null
  for (let i = 0; i < order.length; i++) if (!main && order[i].name !== second.name) main = order[i]
  if (SWAP) [main, second] = [second, main]

  const placed = {}
  const games = {}
  let romulus = null
  // The top screen while it is behind a DS game.
  let behind = null

  const timers = []
  function after(ms, f) {
    const t = new QTimer()
    t.interval = ms
    t.singleShot = true
    t.timeout.connect(f)
    t.start()
    timers.push(t)
  }

  const ours = (w) => w.pid === ROMULUS_PID || /romulus/i.test(String(w.resourceClass))
  const isTop = (w) => ours(w) && TOP_SCREEN.test(w.caption)
  const isRomulus = (w) => ours(w) && !TOP_SCREEN.test(w.caption)

  function put(w, screen, itself) {
    const id = String(w.internalId)
    if (placed[id] === screen.name) return
    placed[id] = screen.name
    workspace.sendClientToScreen(w, screen)
    if (!itself) {
      w.fullScreen = true
      return
    }
    // Emulators fill the screen themselves and hide their menus then. Doing it for them
    // first made Cemu go back to a window.
    after(6000, () => {
      if (!w.deleted && !w.fullScreen) w.fullScreen = true
    })
  }

  if (BROWSING) {
    const place = () => {
      const all = workspace.windowList()
      let front = null
      for (let i = 0; i < all.length; i++) {
        const w = all[i]
        if (!w.normalWindow) continue
        if (isTop(w)) put(w, main)
        else if (isRomulus(w)) {
          put(w, second)
          front = w
        }
      }
      return front
    }
    // A new window takes the focus; it belongs to the one with the controls.
    const settle = () => {
      const front = place()
      if (front && workspace.activeWindow && isTop(workspace.activeWindow)) workspace.activeWindow = front
    }
    settle()
    workspace.windowAdded.connect((w) => {
      if (!ours(w)) return
      settle()
      w.captionChanged.connect(settle)
    })
    workspace.windowActivated.connect((w) => {
      if (w && isTop(w)) settle()
    })
    return
  }

  // The game's two screens fit two displays when the one for the top screen is above.
  const m = main.geometry
  const s = second.geometry
  const stacked = Math.abs(m.y + m.height - s.y) < 3 && m.x < s.x + s.width && s.x < m.x + m.width

  function moveRomulus() {
    if (romulus) return
    const all = workspace.windowList()
    for (let i = 0; i < all.length; i++) {
      const w = all[i]
      if (!w.normalWindow || !isRomulus(w)) continue
      const g = w.frameGeometry
      romulus = { w, screen: w.output, full: w.fullScreen, above: w.keepAbove, x: g.x, y: g.y, width: g.width, height: g.height }
      put(w, second)
      // Or the desktop's panel covers it while the game has the focus.
      if (!(SPLIT && stacked)) w.keepAbove = true
      return
    }
  }

  function restoreRomulus() {
    if (behind && !behind.deleted) {
      behind.keepAbove = false
      behind.fullScreen = true
    }
    behind = null
    if (!romulus) return
    const r = romulus
    romulus = null
    delete placed[String(r.w.internalId)]
    if (r.w.deleted) return
    r.w.minimized = false
    r.w.keepAbove = r.above
    r.w.fullScreen = r.full
    workspace.sendClientToScreen(r.w, r.screen)
    if (!r.full) r.w.frameGeometry = { x: r.x, y: r.y, width: r.width, height: r.height }
    workspace.activeWindow = r.w
  }

  const spanned = {}

  // One window over the border of the displays, its middle exactly there.
  function span(w) {
    const id = String(w.internalId)
    if (w.deleted || spanned[id]) return
    spanned[id] = true
    const h = Math.min(m.height, s.height)
    // KWin keeps full screen windows above a window that isn't: Romulus goes away, and its
    // top screen becomes a plain window as large as the display.
    if (romulus) romulus.w.minimized = true
    const all = workspace.windowList()
    for (let i = 0; i < all.length; i++) {
      if (!isTop(all[i])) continue
      behind = all[i]
      behind.fullScreen = false
      behind.noBorder = true
      behind.keepAbove = true
      behind.frameGeometry = { x: m.x, y: m.y, width: m.width, height: m.height }
    }
    w.fullScreen = false
    w.setMaximize(false, false)
    w.noBorder = true
    w.keepAbove = true
    w.frameGeometry = { x: s.x, y: s.y - h, width: s.width, height: h * 2 }
    workspace.activeWindow = w
    workspace.raiseWindow(w)
  }

  function look(w) {
    if (!w || w.deleted || !w.normalWindow || ours(w)) return
    const known = EMULATORS.test(String(w.resourceClass)) || EMULATORS.test(String(w.resourceName))
    // On Wayland, RetroDECK's emulators (and its message boxes) are all called this.
    const retrodeck = /retrodeck/i.test(String(w.resourceClass))
    const isSecond = SECOND_WINDOW.test(w.caption) && (known || retrodeck)
    if (!isSecond && !w.fullScreen && (!known || w.dialog)) return
    const id = String(w.internalId)
    if (known && LIBRARY.test(w.caption)) {
      // Or it covers the game, which opens after it.
      if (w.fullScreen) w.fullScreen = false
      if (w.output.name !== main.name) workspace.sendClientToScreen(w, main)
      return
    }
    if (isSecond) {
      delete games[id]
      put(w, second)
    } else if (!w.transient && !games[id]) {
      games[id] = w
      moveRomulus()
      if (SPLIT && stacked && /retroarch/i.test(String(w.resourceClass))) {
        // After it has filled the screen itself, or it would do that over this.
        after(w.fullScreen ? 800 : 3000, () => span(w))
      } else put(w, main, true)
    } else {
      if (games[id] && w.fullScreen && placed[id] && w.output.name !== placed[id]) workspace.sendClientToScreen(w, main)
      return
    }
    focusGame()
    // A window that has just opened can't always take it yet.
    after(1500, checkFocus)
    after(5000, checkFocus)
  }

  // The keyboard stays with the game, and the controller: Dolphin, for one, ignores it
  // while another window is in front.
  function focusGame() {
    for (const g in games) if (!games[g].deleted) workspace.activeWindow = games[g]
  }

  function checkFocus() {
    const w = workspace.activeWindow
    if (!w || ours(w)) focusGame()
  }

  // Touching Romulus on the second display brings it to the front.
  workspace.windowActivated.connect((w) => {
    if (w && ours(w)) focusGame()
  })

  workspace.windowAdded.connect((w) => {
    look(w)
    // Emulators name their windows, and fill the screen, after opening them.
    w.captionChanged.connect(() => look(w))
    w.fullScreenChanged.connect(() => look(w))
  })
  workspace.windowRemoved.connect((w) => {
    const id = String(w.internalId)
    delete placed[id]
    if (!games[id]) return
    delete games[id]
    if (!Object.keys(games).length) restoreRomulus()
  })
})()
