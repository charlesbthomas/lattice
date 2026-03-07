-- Lattice default configuration
-- Copy to ~/.config/lattice/init.lua and customize

lattice.grid { cols = 12, rows = 12 }
lattice.leader("ctrl+space")

-- Presets: number keys
lattice.bind("1", lattice.preset("left-half"))
lattice.bind("2", lattice.preset("right-half"))
lattice.bind("3", lattice.preset("left-third"))
lattice.bind("4", lattice.preset("center-third"))
lattice.bind("5", lattice.preset("right-third"))
lattice.bind("6", lattice.preset("left-two-thirds"))
lattice.bind("7", lattice.preset("right-two-thirds"))
lattice.bind("f", lattice.preset("full"))

-- Movement: vim keys
lattice.bind("h", "move-left")
lattice.bind("j", "move-down")
lattice.bind("k", "move-up")
lattice.bind("l", "move-right")

-- Resize: shift + vim keys
lattice.bind("H", "shrink-horizontal")
lattice.bind("J", "grow-vertical")
lattice.bind("K", "shrink-vertical")
lattice.bind("L", "grow-horizontal")

-- Focus: alt + vim keys
lattice.bind("ctrl+h", "focus-left")
lattice.bind("ctrl+j", "focus-down")
lattice.bind("ctrl+k", "focus-up")
lattice.bind("ctrl+l", "focus-right")

-- Window cycling
lattice.bind("n", "cycle-next")
lattice.bind("p", "cycle-prev")

-- Tile mode: snap all windows into a tiled layout (toggle)
lattice.bind("t", "toggle-tile")

-- Meta
lattice.bind("r", "reload")
lattice.bind("q", "quit")
