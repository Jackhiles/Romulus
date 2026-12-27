// Loaded into KWin (Plasma 6) by Romulus while a game runs with a second display: the game
// goes on one display, its second screen (Wii U GamePad, 3DS touch screen) or Romulus on
// the other. Romulus goes back where it was when the game's windows are gone.
(function () {
  const SWAP = __SWAP__
  const ROMULUS_PID = __PID__
  const EMULATORS = /retroarch|azahar|citra|cemu|dolphin-emu|pcsx2|duckstation|ppsspp|rpcs3|eden|lichii|melonds|xemu|vita3k|primehack|mame/i
  // Azahar calls its second window just "Azahar"; the main one has the version in its name.
  const SECOND_WINDOW = /gamepad view|secondary window|^azahar$/i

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

  const isRomulus = (w) => w.pid === ROMULUS_PID || /romulus/i.test(String(w.resourceClass))

  function put(w, screen) {
    const id = String(w.internalId)
    if (placed[id] === screen.name) return
    placed[id] = screen.name
    workspace.sendClientToScreen(w, screen)
    w.fullScreen = true
  }

  function moveRomulus() {
    if (romulus) return
    const all = workspace.windowList()
    for (let i = 0; i < all.length; i++) {
      const w = all[i]
      if (!w.normalWindow || !isRomulus(w)) continue
      const g = w.frameGeometry
      romulus = { w, screen: w.output, full: w.fullScreen, x: g.x, y: g.y, width: g.width, height: g.height }
      put(w, second)
      return
    }
  }

  function restoreRomulus() {
    if (!romulus) return
    const r = romulus
    romulus = null
    delete placed[String(r.w.internalId)]
    r.w.fullScreen = r.full
    workspace.sendClientToScreen(r.w, r.screen)
    if (!r.full) r.w.frameGeometry = { x: r.x, y: r.y, width: r.width, height: r.height }
    workspace.activeWindow = r.w
  }

  function look(w) {
    if (!w || w.deleted || !w.normalWindow || isRomulus(w)) return
    const known = EMULATORS.test(String(w.resourceClass)) || EMULATORS.test(String(w.resourceName))
    // On Wayland, RetroDECK's emulators (and its message boxes) are all called this.
    const retrodeck = /retrodeck/i.test(String(w.resourceClass))
    const isSecond = SECOND_WINDOW.test(w.caption) && (known || retrodeck)
    if (!isSecond && !w.fullScreen && (!known || w.dialog)) return
    const id = String(w.internalId)
    if (isSecond) {
      delete games[id]
      put(w, second)
    } else if (!w.transient && !games[id]) {
      games[id] = w
      moveRomulus()
      put(w, main)
    } else return
    // The keyboard stays with the game.
    for (const g in games) workspace.activeWindow = games[g]
  }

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
