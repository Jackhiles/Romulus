package io.github.jackhiles.romulus.host

import androidx.core.content.FileProvider

/** Romulus' own provider: the Tauri app already declares androidx's FileProvider (with its
 *  own authority and paths), and the manifest merger allows one entry per class name. */
class RomulusFileProvider : FileProvider()
