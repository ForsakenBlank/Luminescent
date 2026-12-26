# Changelog

## 2.0.6

* **Screenshots**: Ctrl+Alt+A freezes the screens. Drag an area, click a window or press Space for the screen, then draw on
  it, blur or pixelate parts, number things, and copy, save or pin it, or read its text or QR code. The Screenshots page
  keeps the last 20. Settings, Screenshot has the hotkeys, the folder, a delay and what happens after choosing.
* **Screenshot** can record: **Record it** beside the area, or a hotkey for an area or the whole screen, as a video or a GIF,
  with the sound of the computer or the microphone. A small chip has the time and **Stop**; the hotkey and the tray stop it
  too. It uses gpu-screen-recorder or wf-recorder, and says how to get one (Linux).
* **Looks** at the top of the **Themes** page: save how everything looks under a name (theme, bar, overlay, boxes,
  animations, Hyprland, Caelestia), or start from one of seven. **Back to the look before** always works. A look can be
  shared as a .lumlook file: importing one shows what it changes, and it never has commands or hotkeys in it.
* **Follow Caelestia**, a new built-in theme: Luminescent takes the colours of the shell and takes them again whenever the
  wallpaper, or light and dark, changes them. Hard to read texts are put right; **Settings → Caelestia & Glass** has a
  switch for that and one for its font.
* **Caelestia & Glass** opens on a **Settings** page with every option the installed shell has: search, switches, choices, the
  bar's entries dragged into order, and Reset to take one out of shell.json again. The files are still there under Shell
  files.
* **Quick ring**: hold a key or a mouse button and up to eight choices appear round the mouse. Move towards one and let go.
  Anything the command palette has can go on it, your own keybinds and a second ring too. Three looks, its own size, and a
  window where you drag things onto it. It has no key until you give it one.
* **Command palette**: finds installed programs, single settings (Enter shows the row, **Turn on/off** switches it), saved
  snippets by name, conversions and date sums ("5 km to mi", "today + 45 days"), and shows the hotkeys of actions. New rows:
  Check my setup, Open the data folder, Export a backup.
* The **command palette** lists the open windows (Hyprland): Enter goes to one, Ctrl+Enter brings it to where you are and
  Delete closes it. New hotkeys in **Window Snapper** keep a window on top, send it to a scratchpad and show that.
* **Wallpapers** page (**Settings → Overlay → Navigation bar** adds it): pictures, GIFs and videos from your folders with
  search, favourites and a filter by colour. A click sets one, a right-click also makes a theme from it or gives it to the
  theme you have. A slideshow, and hotkeys for the next, the previous and any other one.
* **Widgets for the dashboard** (+ Add → Widget): a big clock, the month, what is coming up, what is playing, rings for the processor,
  graphics card and memory, the volume, running timers, your pinned note, and lock, sleep, restart and shut down.
* Dashboard boxes can show what a script of yours prints (**Add → Widget → Output of a script**): text, one big number, a
  bar, or JSON with an icon and a colour, which takes the output of Waybar modules too. A click can run a second command.
* A navigation bar of your own (Settings → Navigation bar): twelve ready-made styles (Classic is the bar as it was),
  and options for its edge, place, shape, rounding, icons, marker, text, colours, border, shadow, glow and more, with a
  live preview. Save your own styles, and copy and paste them as a line of text. A clock, battery, what is playing,
  search and other things can sit at its ends, and it can hide until the mouse reaches the edge.
* **Themes can change shapes and motion, not only colours.** The theme editor's new **Style** page sets corners, line
  thickness, shadow, glow, the pattern behind the overlay, animations, a font for code and the notification cards, with
  five styles to start from. Themes you have look as before.
* **System Settings → Animations**: how Hyprland moves windows, workspaces, bars and the border. Five ready-made sets, or for
  each kind its time, style and a curve to pull into shape, with a small picture that plays it. **As your config has it**
  gives yours back.
* A **theme for the day and one for the night** (**Settings → Appearance**): at two times, or when the sun rises and sets
  where you are. A theme you pick yourself stays until the next switch.
* **Notifications** page: the last 100, by day, to copy or delete, with a chip on the overlay for the new ones. **Do not
  disturb** (tray, palette, a hotkey, or by itself in full-screen apps) keeps cards away but errors and, if you like,
  reminders. Cards can have buttons: Update now, What changed, Skip, Open the log, Stop the sound. They can show on the
  screen with the mouse.
* **My keybinds** can be for one app: **Only in** in the dialog takes the class of an open window. The same keys can do
  something else in every app, and what is for no app in particular is used everywhere else.
* **Automation** has 21 new nodes. Triggers: a window opens or closes, the workspace changes, a monitor is plugged in, full
  screen, submaps, another track, a notification of another program, a USB device, the lock screen, sunrise and sunset.
  Actions: go to a workspace, move or change a window, open something on a workspace, any Hyprland dispatcher, media
  control, parts and colours of Caelestia, brightness and night light, a screenshot, and where the sound goes. **Window
  focused** fires at once on Hyprland.
* **Keybinds as a map**: List / Map at the top right shows a UK keyboard and a mouse with what each key does while Super, Ctrl, Alt or
  Shift is held, in the colour of whose it is, clashes in red. Click a key to change it, or a free one for a new keybind.
* **A Reminders page** (Settings → Navigation bar → Pages, or a box on the dashboard): type "in 20m take the bread out", see what is coming
  up by day, put one off, leave one out, switch it off, edit it or delete it with Undo. The Calendar has "+ Reminder" for the day
  you look at.
* **Boost** has profiles: Quiet, Balanced, Gaming and your own, set with one password for all of it and only where something
  differs. **Settings → Performance** can put the last one back at login. Hyprland effects changed there stay after a config
  reload.
* **The page switcher is at the very top** when the overlay covers Caelestia's border and bar, and it, the page and
  the ✕ are centred on the whole screen. They still kept 10 px free for the border underneath. The dashboard's
  boxes stay where they are.
* **One fixed speed for gaming mice.** The DPI buttons of a mouse like the G502 change its speed inside the mouse,
  where Hyprland can not see it. **System Settings → Mouse → Mouse buttons and DPI** sets the speed and the polling
  rate in the mouse itself, makes every step of those buttons the same speed, and can turn them into plain buttons
  for Keybinds. Restore puts everything back. It needs ratbagd; the page shows the command that installs it.
* **No more thin line between Caelestia's border and the overlay.** The border ends in a pixel you can half see
  through, which the overlay could not reach. **Settings → Overlay & Interface → How far the dim reaches under the
  border** sets how much it goes under.
* **The cheat sheet, reminders and Screen Doodle show above the overlay** when it covers the bars. Notifications no
  longer stay above games and videos after that overlay was closed.
* **The overlay follows the bar.** Opened before Caelestia had started, or after its bar was shown or hidden, it was
  up to 60 px off until the next open.
* **Esc closes one thing at a time.** In a question, a text box or while a hotkey was being recorded, the same Esc
  also closed the overlay, a panel or edit mode behind it, and locked the vault. A search box with text in it is
  emptied first.
* **Recording a hotkey hears Super**, extra mouse buttons and the media keys. In normal windows Ctrl alone ended the
  recording, and Super+K was saved as K, which then took that letter from every app. Shift+1 is stored as that and
  not as Shift+!, and Alt alone can be recorded for Screen Doodle.
* **The theme editor asks where you can see it.** "Close without saving?", Reset and the Caelestia extras asked in an
  invisible window, so Cancel seemed to do nothing. Enter saves again in the theme editor, the colour picker and
  the quick tools.
* **Ghost Vault keeps your edits and leaves nothing behind.** A file opened from the vault and changed goes back into
  it when the vault locks; the change was wiped before. It says so 30 seconds before it locks by itself. Copies
  left by a crash are wiped at the next start, and a new option for each of these is in Settings → Ghost Vault.
* **The vault locks when the computer sleeps or the screen is locked.** It stayed open all night.
* **Moving a folder into the vault no longer destroys what its links point at.** Links stay where they are.
* **A damaged vault list comes back** from a second copy, with a message instead of an empty vault. **Vault options →
  Check vault** finds files that lost their name, and a vault whose key file is missing is never written over.
* The Confirm box in the vault's Change password and Decoy password can be typed in, and a click on a file no longer
  locks the vault when it is a normal window.
* **Timers count while the computer sleeps**, and one that ran out rings as soon as it wakes up. **Settings → Timer →
  Keep counting while the PC sleeps** turns it off.
* **Snoozed reminders come back.** Snooze on a one-off reminder ("remind me in 20m", a to-do's due date) lost it for
  good, and 30 minutes or an hour went off again at once. After a night asleep, "every 30 minutes" is one reminder
  and not a burst of them.
* **Calculator**: `max(100,200)` is 200 and no longer 100,200.
* **Save & Apply saves only what you changed.** It wrote every setting on the page, so a module switched off from the
  tray came back on and a reminder made in the palette was lost. The page now also follows changes made elsewhere
  while it is open.
* **A theme that switches the settings profile brings that profile's hotkeys and module settings** with it, and
  unsaved edits no longer drag the old profile's values into the new one.
* **Every dashboard has its own Tools box.** On a copied dashboard it showed and moved the first one's.
* **A mistake in Caelestia's shell.json no longer costs you the file.** With a comma too many in it, a theme or the
  workspace sets replaced it with only Luminescent's own keys. Now it is left alone, and you are told.
* **Editing a Hyprland keybind keeps its keys.** Changing only the command of a bind on `period`, `Minus` or
  `mouse_down` wrote broken keys into the config. A mistyped combo is refused with a reason.
* **Your own keybinds that were refused stay in the list**, in red with the reason, so they can be changed or
  removed. Keys your Hyprland config uses are refused before they are saved.
* **Automation: copied text can no longer run as commands.** What {input}, {clipboard} and variables bring into Run
  command stays plain text on new nodes. Nodes you already have work as before and show a warning with the box to
  tick. Open never hands such text to a shell.
* **Automation: delete is careful.** Deleted files go to the bin (**Settings → Automation**), your home folder is
  never deleted, and a path with an empty {input} in it is refused: `~/Downloads/{input}` was all of Downloads.
  Copying a file onto itself no longer empties it.
* **Automation: Idle / back sees the keyboard.** Five minutes of typing counted as being away, and could lock or
  suspend the computer. A playing video counts as being here, which can be switched off.
* **Automation**: editing the canvas no longer winds counters back or fires a date twice, and decimals such as 0.5 can
  be typed into number fields.
* **Screen Doodle keeps your drawing.** Closing the overlay while the other monitor had the focus, or changing the
  pen's colour in Settings, wiped it. A shape counts when the draw key is let go before the mouse button, and undo
  takes back the mark drawn last.
* **Hearing Guard gives every app its volume back** when the output changes, a headset disconnects or the sound server
  restarts. The next track of an app that was turned down no longer stays quiet.
* **Stripping a video keeps every sound and subtitle track.** A recording with the game and the microphone apart lost
  one of them.
* **Deleting from Prompt Log leaves every other line exactly as it was**, also with accents and other letters, and
  keeps the commands you ran since the list was opened.
* **Shared themes bring everything along**: terminal, glass, window borders, cursor, cava, cmatrix, GIF speed and the
  pictures for the terminal and the lock screen were left out.
* Colour picker: Cancel really puts everything back. A part's colour that followed the theme follows it again, and
  ◐ goes back to one colour. Dragging a Caelestia or terminal colour is one step to undo and one line in Recently
  changed. The picker stays on the screen when it grows for a gradient, and Done and Cancel are always in sight.
* Dashboard: Tidy up and its Undo no longer move boxes sideways when a bar is on the left.
* Media keys reach the player that is playing, also when the media panel was never opened.
* Game mode stays off when you stop it while a game from the list is running. It starts by itself again the next time
  that game is opened.
* The clock, the logo and the hints on the overlay have a soft shadow behind them, so they can be read on any
  wallpaper. Settings → Overlay & Interface can make it a pill or take it away.
* The bar can be used in more ways: right-click it for styles and places, drag a page to another place, drag the bar to
  another edge in the ✎ edit mode, turn the wheel over it, press Ctrl+Tab, or middle-click a page to open it as a panel.
  Holding Ctrl shows the numbers for Ctrl+1 to 9. It never runs off the screen: with many pages it goes over to
  icons, and then to a menu.
* An open page that is not on the bar has a place there while it is open, and you can choose which page Luminescent
  opens on.
* Themes can bring their own navigation bar (Theme settings → Navigation bar). It goes along in shared themes.
* **Notifications keep clear of the overlay's page switcher, ✕ and ✎** while it is open. One that was already up stays
  in front of the overlay and can be clicked, and a stack that is too tall for the screen waits its turn instead of
  running off the edge.
* **The cheat sheet shows your own keys too**: dashboard items, automations, themes and My keybinds. Keys are drawn as
  keys, nothing is left out when there are many, and in toggle mode you can type to find one.
* **Crossfade when the theme changes** works again: the colours blend over about a third of a second.
* **The status chips under the clock show running timers and a new version** again. "CPU and memory" shows something,
  "Now playing" follows the music without the mouse moving, and "Running timers" no longer needs the tray setting.
* **Clicking outside the command palette closes it**, and no longer the overlay behind it. The chosen row is always in
  sight.
* **A warning on screen can no longer be closed by the space bar you were already pressing.** Settings → General sets
  how long it waits.
* **Unplugging a monitor while the overlay is open** no longer puts two of them on the one that is left.
* The compose key and dead keys (é, ñ, ü) work in the overlay's text boxes. Recording Ctrl+2 as a hotkey no longer
  switches the page. "Your own text" asks on one screen only.
* **A keybind that "works while other keys are held" needs its own modifiers again.** A plain F could set off a Ctrl+F
  keybind after a start, and of two such keybinds on one key only the last one worked.
* **Keybinds can be edited while your Hyprland config has a mistake somewhere else.** Every edit was undone. The page
  now shows the mistake, with a button that opens it.
* **A clash with a bind on a key code is seen** ("code:10" is the 1 key), and so are the keys of the workspace sets, which
  are in the Keybinds list now. A hotkey and a hold key can no longer be on the same key.
* **You are told when hotkeys did not come back after a config reload**, and one key Hyprland does not know no longer
  switches the others off.
* **Workspace sets give things back.** Your own binds work again as soon as you switch scrolling, digits, moving or the
  second set off, and Caelestia's bar gets its old number of workspaces back.
* **Window borders and blur go back when Luminescent quits.** After a restart it took the theme's borders for your own.
* **Switching Caelestia & Glass off puts Caelestia back** as it was before the theme (an option turns that off).
  Unticking a theme extra (cursor, cava, cmatrix, the glow) works at once.
* **Shell files keep your edits** when you look at another tab, and ask before writing over a shell.json that something
  else changed. Text that is not valid JSON stays in the text view, with the place of the mistake.
* **Caelestia look in the theme editor shows Caelestia's own defaults** for what is not set. Ticking Text size started at
  70 %, and Rounding at 0.
* Caelestia's extras notice an update of Caelestia in every case. "Add the app I click next" waits for a real click and
  no longer takes the first window the mouse passes over.
* **The dashboard's search box runs what it marks.** The arrow keys pick another match, and Enter runs it and hides the
  overlay, as a double-click does.
* **Sort items A-Z keeps your headings and separators** and sorts the items between them. New boxes go to a free place
  and not on top of another box, and a box saved on a larger screen moves with the first arrow key.
* **A copied dashboard's groups run its own items**, two items of a group that ask for arguments both get to ask, and
  "Move to tab" lists the boxes of the right dashboard.
* **Lock screen is back on the dashboard's toolbar** with Caelestia (Settings → Dashboard turns it off). Boxes light up
  under the mouse again, and ROOT is red.
* **Leaving a page while a hotkey is being recorded** no longer switches every hotkey off.
* Every label on the Settings page is level with its control, and the page no longer reads the profiles from disk on
  every frame. Dialogs of the dashboard open on the screen you clicked on.
* **"Use as accent" and colours from Caelestia or Atlas show on themes with gradients.** A gradient was drawn over the
  new colour, so nothing seemed to change.
* **The theme editor never loses your work.** Opening another theme's settings asks first, and Save keeps what was
  changed elsewhere meanwhile (a new name, folder or accent). A theme that was deleted while you edited it comes back.
* **Reset a built-in theme** asks, and puts back the colours, font and corners only; its hotkey, wallpaper and desktop
  parts stay unless you pick "Reset everything".
* **A theme's own look for one module** is used on its overlay page and dashboard box too, not only in its panel
  (Settings → Appearance turns it off). "Folder cards" and "Folder card outline" colour the folders of Snippets.
* **Drop-down lists scroll** when they are long, and the arrow keys and Enter work in them. The mouse wheel over a slider
  you clicked no longer scrolls the page as well, and a fine wheel no longer jumps.
* The colour picker offers the colours of the theme you are editing and measures against its background. Hard colour
  stops in a gradient are hard. Exporting and importing a theme with a big picture no longer freezes the window.
* Switching between themes with big wallpapers or GIFs no longer fills the video memory, and lists of gradient cards
  scroll smoothly. Labels in the theme editor line up, and its window has its border and round corners at the bottom.
* **Monitor brightness works with NVIDIA cards.** Its driver does not say which bus a monitor is on, so System Settings
  showed no screens; they are found by what the monitors say about themselves now.
* **Processes fits its page.** The toolbar and the table ran off the right edge at every width. Columns can be dragged
  wider, a table that is too wide scrolls sideways, and moving the mouse no longer sorts every process again.
* **Performance graphs show the time they say**, and break where nothing was measured instead of joining old readings to
  new ones. The first numbers after opening are real and not 0 %.
* **System Settings reads a page again when you open it** (an option turns that off), so the volume, the screens and the
  options are what they are now, also after a monitor or a headset was plugged in. A slider whose change failed goes
  back to the real value.
* **Night light says On only when it is on.** Without a tool for it the page shows the command that installs one.
* **Quick rules in Performance count at once for an app that is running**, and keep the cores you picked. Game mode says
  which apps it could not raise again, keeps a HUD you had on, and puts things back even if you quit while it waited
  for a password. "+ Running app" needs one click.
* **"Drive nearly full" is told once** and not every ten minutes, and drives can be left out. A VPN no longer doubles the
  network speed, and "since Luminescent started" really is that. System Monitor no longer freezes when the clock is set
  back.
* **Backups hold everything.** Performance's widgets, alerts and rules, Prompt Log's pins, window places, favourite
  fonts and the pictures of themes were left out. A backup that fails half way no longer destroys the older one.
* **Answers you asked for always show.** With notifications switched off, "Check for updates" and "Update now" said
  nothing at all, not even that they failed. A failed daily check is tried again after ten minutes instead of a day.
* **Nothing waits for the disk.** Settings and usage are saved in the background, "Show in file manager" no longer
  freezes the overlay, and a file that can not be saved (a full disk) says so.
* **Hotkeys can be swapped in one Save.** Giving a tool's key to the overlay was refused because the tool still had it.
* Keep awake says when it goes on or off (**Settings → General**). Weekly backups and the log file can be switched on
  and off without a restart. Turning Ghost Vault off while it works no longer freezes the app.
* **Automation: what you wire happens in order.** Type text and Copy to clipboard say done when they are, so an Enter
  behind them no longer lands in the middle. A command that was cut off or crashed counts as failed, a closed
  terminal window ends its command, and long lists no longer switch the workspace off as "a loop".
* **Automation: real loops are stopped.** An event the workspace caused itself does not fire it again. Slow web
  requests, downloads and file jobs wait their turn, and a message from a quick flow is one box and not dozens.
* **Automation: editing leaves running things alone.** Undo restarts only what it changed, a trigger waits until you
  stop typing, Variables saves only what you changed, and nodes from a newer version are kept.
* **Automation: Cut (Ctrl+X)**, keys to press can be typed, Delete, F and Ctrl+V can be recorded, the right-click
  menu opens its categories beside it, and "Choose…" shows where nothing is chosen yet. Big downloads are no
  longer cut off after a minute, and a broken one leaves the older file alone.
* **Snippets: pictures paste as pictures**, terminals get Ctrl+Shift+V, and a renamed folder keeps its order
  (**Settings → Clipboard**). Thumbnails no longer cancel each other while the mouse moves. A name that would hide
  a file is refused.
* **Calculator:** `100 - 20% - 10%` is 72 and `200*-10%` is -20. Long results stay inside the panel, currency rates
  no longer get a week old, and "Update currency rates" says whether it worked. ↓ gives back what you were typing.
* **Notes:** undo brings a deleted sticky note back to the screen, a task you are typing is not lost when the panel
  closes, boxes in the preview can be ticked, and moving a note up or down works beside pinned ones. Due dates set
  while Reminders was off are picked up when it is switched on.
* **Calendar and reminders:** the Calendar opens on today, "every 30 minutes" is no longer listed at 00:59, and the
  next-reminder time counts from the last one. Snooze on a test reminder only closes it.
* Timers: "3m 2 eggs" is three minutes for "2 eggs". Today and Calendar are read in the background.
* **One screen tool at a time.** The ruler, the colour picker and text grab opened on top of each other; now the second
  takes over with the same picture, and the same hotkey puts a tool away. The overlay goes before the picture is
  taken, and a screen that does not answer says so where the tool was dead until a restart.
* **Ruler:** a 100 px button measures 100 and not 99, the tag says what was copied, and a drag flung over the edge ends
  on it. Monitors with 10 bits a colour, and ones that are turned, can be grabbed.
* **Screen Doodle:** the tools follow the mouse to the other monitor and can sit on any edge, copies leave them out, and
  a failed copy no longer puts a black picture on the clipboard. Alt+Tab and Ctrl+Alt hotkeys no longer start
  drawing, and the click that ends your typing does nothing else.
* **Window Snapper: undo puts a window back** where it was, floating or tiled, and full-screen windows can be snapped.
* **Media controls:** play goes back to the player that pause stopped, and a player you picked no longer sticks for ever:
  click its name for a list with Auto (or pin it, **Settings → Media**). A player that hangs holds nothing up, covers
  are cut from the middle, and Spotify's can be downloaded if you switch that on.
* **Hearing Guard:** after a crash, a turned-down app gets its volume back when it plays again, and never another app's.
* **Ghost Vault:** the recovery key is no longer left in plain text beside your decrypted files (an old copy is pointed
  out, with a button to delete it), and the decoy password can not be the same as the real one. A double click on a
  folder stays in it, search results can be opened and right-clicked, and "Decrypt folder" keeps its sub-folders.
  A failed delete, re-encrypt or password reset loses nothing and says so.
* **Metadata Stripper:** a failed or stopped job leaves no half-made file, animated PNGs keep their frames, scans with
  several pages are left alone, and links, permissions and dates stay as they were. Folders show how far they are and
  can be cancelled; phone photos preview upright.
* **Atlas Sync:** the panel says when a code was wrong or a sync failed, listening ends after 10 minutes without a sync
  (**Settings → Atlas Sync**), a silent connection no longer blocks it, and events missed during sleep are still told.
  0 minutes and midnight now mean that.
* **Prompt Log:** a command runs in the shell it came from (fish, bash or zsh, with your aliases) and asks first.
  Pinned commands can be deleted, and a linked history file stays a link.
* **A page whose module is off can be turned on there.** Notes, Timers, Calculator, Performance and the others say what
  the module does, with **Turn it on** and **Open its settings**. Only Clipboard had a button before.
* **The command palette says when nothing matches**, and the selection follows the mouse.
* **Clock and chips make room for the page.** On smaller screens they lay on its corner. A long reminder is cut off
  beside the page (point at it to read it all). **Settings → Overlay & Interface → Clock and chips on pages** can also
  hide them there, or leave them as they were.
* **How the overlay opens** is a choice now: fade, drop in or zoom (Settings → Overlay & Interface). The Caelestia
  animation style drops it in. Pressing the hotkey again while it closes no longer makes it blink.
* **Warnings have one warning sign**, not two, and the big one's icon is level with its title.
* **Pages in a pop-up or on the dashboard no longer repeat their name** under the header that says it already.
* **Open an app, by keyboard.** In the keybind window the arrows, Enter and Tab pick from the list of apps, Esc closes
  the list, and the apps have their icons. Typing "fire" and pressing Enter used to save a keybind that ran "fire"; a
  name that is no app and no program is now refused with a reason.
* **The Keybinds list works from the keyboard:** arrows, Enter opens, F2 edits, Delete removes. Right-click copies the
  keys or the command, a third click on a header brings back the order of your config, and an empty list says why.
* **Pick Caelestia's colours with the colour picker.** Click a swatch on the Colours page (or in the shell files), and
  right-click it to copy or reset. **Live preview** shows a colour in Caelestia while you change it.
* **Searching in Settings lists everything it finds**, from every section under each other. Words can be in any order,
  and the names of choices count too: "top right" finds where notifications go. Enter goes to the first one. The old
  way, one section at a time, is a switch in Overlay & Interface.
* **Settings show what you changed.** A dot marks a setting that is not saved yet, the "3 unsaved changes" in the footer
  lists them, and a button beside each setting puts its default back. Ctrl+S saves, Ctrl+F searches, Reset page asks
  first, and leaving the page with unsaved changes says so.
* **Every setting has a line that says what it does.** More than 150 had none.
* **Buttons with nothing to do are grey:** Copy image in an empty QR window, Save & Apply with nothing changed. The
  Calendar offers to set Atlas Sync up instead of syncing with nothing.
* **The Dashboard works from the keyboard.** The arrows go from item to item, Enter runs one and the menu key opens its
  menu. **Settings → Dashboard** can also run items with one click, keep the overlay open after running one, and say
  in each item's tip how often it was run.
* **Boxes that are new or come from another screen fade in**, the selection is gone when the overlay opens again, the
  selection band is drawn over the boxes, and a locked layout shows no resize arrows.
* **The tips in the bottom toolbars go away once you know them.** They fold into a "?" after you have used them a few
  times (Settings → Overlay & Interface → Tips in the bottom toolbars).
* **You can see where the keyboard is.** A ring shows which button, tick box or slider Tab has reached; clicks leave none.
  The arrows move a slider, the hue strip and the colour square step by step instead of jumping to the next control.
* **Explanations are easier to read.** The grey help lines were too faint in the Dark and Light themes. **Settings →
  Appearance → Text contrast** goes back to the old grey, or further. The smallest captions are a little bigger.
* **One look for everything that opens a list:** drop-down boxes, the font picker and menu buttons have the same arrow, and
  Tidy up and Snooze are one button with their choices on the right.
* **The font picker works from the keyboard:** type, arrows, Enter.
* **The theme editor shows what a theme changes.** A dot marks every page and part with a look of its own, "Only
  changed" and a search box shorten the list, and a right-click resets one. The preview shows the background picture,
  its opacity, the glow and the font at once, and Undo says what it will undo.
* **A theme keeps its hotkey** when you record one that something else uses. Save used to drop both.
* **Performance says what it is doing.** Processes and the widgets say "Reading…" until there is something to show, a
  search without a match can be cleared, and an empty graphics card says why: none found, the driver stopped answering,
  or left out after a freeze. When the readings stop, the page says for how long.
* **Graphs and temperatures suit the theme.** On light themes the yellow and orange could hardly be read. From which
  temperature on something is warm or hot is a setting now (Settings → Performance).
* **One unit for memory.** Performance said GB and System Monitor GiB for the same number. Settings → Performance →
  Memory and disk units picks GB, GiB or thousands for all of them.
* **App names in narrow widgets stay readable:** values that do not fit are left out instead of lying over the name.
* **No Touchpad page without a touchpad** (Settings → System Settings can show it anyway).
* **Quit everything has no key on a new install.** Ctrl+U clears the line in every terminal. Yours stays as it is; one
  card tells you about it if it is still Ctrl+U.
* **When Luminescent had to restart itself it says so**, with the page it hung on, and safe mode stays safe mode.
* **An update is one notification that counts up**, with a bar, also in Settings → Updates. It used to be a dozen.
* **"What is new" is easier to read:** headings, bold and bullets instead of raw text with odd line breaks.
* **Keep awake survives a restart or an update of Luminescent**, and a restart of the computer when Settings → General
  says so.
* **Desktop notifications have the Luminescent icon**, and the tray menu no longer says "((none))" for a key you cleared.
* **The Automation page looks how you like it.** Settings → Automation: curved, angled or straight wires, dots, lines or
  nothing behind the nodes, coloured headers or compact nodes, and a snap grid of its own.
* **Nodes explain themselves.** Point at a header to read what the node does, or at its foot to read all of an error and
  what was sent on last; a right-click copies the status.
* **Adding nodes is quicker.** The search puts the best match first, the types used last are on top, and two nodes added
  in a row no longer lie on top of each other. The map of a big workspace is drawn over the nodes, in the corner you
  choose, and the Workspaces menu opens right above its button.
* **A reminder says when it fires next** ("Next: Tue 23 Dec 09:00 (in 14 h)"), and warns when it never will because the
  time has passed or no day is ticked.
* **The Calendar's dots mean something.** Each has the colour of what it stands for, and a reminder that comes every day
  no longer marks every day (Settings → Overlay & Interface can bring that back).
* **Notes and Clipboard say what they do.** "Paste here" is now "Save clipboard here", a new note takes one dialog, and
  removed tasks and Clear done can be undone for 12 seconds. Done tasks can move to the bottom.
* **Small, medium or large cards on the Clipboard page**, with the buttons at the top or Ctrl and the wheel.
* **Screen tools explain their keys the same way:** a small bar at the top of the screen the mouse is on, readable over
  any picture and out of the way when the mouse comes near. Settings → Overlay & Interface can switch it off.
* **The ruler's crosshairs stay** after a measurement, so the next one is not guesswork. Earlier measurements can stay on
  the screen too (Settings → Screen Ruler).
* **Doodle from the keyboard:** while drawing, 1 to 7 pick the tool, 8 fills shapes, [ and ] change the size. The tool
  buttons say what they are when you point at them.
* **Esc lifts Doodle's blackboard** when nothing is being drawn.
* **The Prompt Log works without the mouse:** type to search, the arrows choose, Enter copies, Ctrl+Enter runs, Del
  deletes, Ctrl+P pins. Enter and a double-click can also copy and close, or run (Settings → Prompt Log).
* **The Metadata Stripper shows what matters first.** The place, camera, dates and names in a file are on top in red, and
  facts such as its size are folded away. It also lists when a photo was taken and the camera's serial number, which
  it removed before but never showed.
* **The overlay can leave your other monitor alone.** Settings → Overlay & Interface → Screens the overlay covers: all of
  them, the others only dimmed (clicks go through), or only the one it opens on. The other screens can have a dim of
  their own.
* **"Coming up" on the overlay:** the next few reminders, Atlas events and tasks, in order. Add it with ✎, then + Add.
* **A welcome tour** on a new setup: three cards with the main keys and a button for your first item. "Show the welcome
  tour" in the command palette brings it back.
* **Pause every hotkey** with one key (Settings → General) or from the tray: in a game or a remote desktop all keys go to
  the app until you press it again. Game mode can do it by itself. The tray icon goes grey meanwhile.
* **Themes can move Caelestia's bar.** Theme editor → Caelestia look has the bar's edge, whether it hides, its clock,
  tray and workspaces, how fast things move, and the visualiser. Compact, Airy and Hidden bar fill in a few at once.
* **Caelestia's own things as tools:** its dashboard, launcher, sidebar, power menu, settings, game mode, keep awake,
  screenshot and a random wallpaper are in the command palette, for hotkeys and in Automation. Luminescent's notices can
  come up as Caelestia toasts (Settings → Caelestia & Glass).
* **Undo on the Dashboard.** Ctrl+Z takes back what you deleted, moved, renamed or sorted, up to 50 steps, and
  Ctrl+Shift+Z does it again. After a deletion the toolbar offers it too.
* **Add apps from a list.** "Add apps…" in a box's menu searches your installed apps; tick as many as you like. The item
  window has "App…" next to "File…".
* **The Dashboard's toolbar can be on any edge**, or hide until the mouse is there (right-click the Dashboard → Toolbar).
  Tidy up keeps the boxes clear of it.
* **A dashboard as a file:** Dashboards menu → Export or Import (.lumdash), to share one or take it to another computer.
* **Try a theme while you edit it.** "Try it live" in the theme editor shows Luminescent itself in the colours you are
  working on; Cancel puts everything back. "Save and use" does both at once.
* **Red, amber and green are part of a theme now** (theme editor → Colours → Status): errors, warnings and what went well.
* **The theme editor says when a text is hard to read**, with the number and a Fix button.
* **Themes page:** search, drag a card between two others to put it there, drop one anywhere in a folder, make a theme
  "From a picture…", and export a whole folder.
* **Gaming HUD:** pick its screen and how far it is from the edge. It no longer changes size with every number, can have
  small graphs, a border and a colour of its own, and is back after a restart. Minimal, Full and Bar set it up at once.
* **System Monitor shows what you want:** right-click it for VRAM, temperatures, disk, battery and more, as graphs, bars
  or numbers, over up to 15 minutes. Its page on the overlay is a full page of graphs now.
* **System Settings has a search** over all its pages. Windows & desktop has headings and three presets, and what you
  changed has a dot and a Reset of its own.
* **Brightness keys** for all monitors at once, one slider for all of them, and night light by the clock (Settings →
  System Settings). hyprsunset changes its warmth without starting again.
* **Processes from the keyboard:** arrows select, Delete ends, Shift+Delete forces, Ctrl+F searches. The selected app's
  path and command are written out, ending Hyprland or your bar says what that does, and Performance opens where you
  left it.
* **More for scripts and your own binds:** `luminescent ctl toggle`, `hide`, `module notes off`, `keepawake on`, `hotkeys
  off`, `automation pause`, `get`, `restart` and more. `luminescent ctl help` lists them. Changing settings with
  `ctl set` has to be allowed first (Settings → General).
* **Tray:** a middle click opens the command palette (or what you choose), and the wheel can change the theme or the
  volume. The menu can list your themes, the overlay's pages and an update check (Settings → General → Tray menu).
* **Safer updates:** a download is checked against the hash GitHub has for it, and when a new version fails to start
  twice, the one before is put back and started.
* **Automations say when a step fails.** A card names the node and the reason, at most once a minute, and thirteen more
  nodes have a "failed" output to wire. Until now most of it was only on the canvas or in the log (Settings →
  Automation).
* **History of your automations:** the History button on the Automation page lists what ran and what failed, also while
  the overlay was closed, with what went in and out. A click goes to the node, and "Send this input again" tries it
  once more.
* **Text you put into a web request can not break it.** In a JSON body, quotes and line breaks in {input} are escaped,
  and {input:json}, {input:url} and {input:q} do it anywhere else.
* **Bigger automations are easier to keep in order:** coloured frames that move what is in them, nodes in a colour of
  their own or folded to their ports, lining up, Tidy up, Ctrl+F to find a node, arrow keys to nudge and a tap of Space
  to add one. Right-click a node or the canvas.
* **Five automations to start from** on an empty workspace: a break reminder, Game mode with a game, a wallpaper
  slideshow, a battery warning and a morning set-up. A deleted workspace can be brought back from the workspace menu.
* **Timers:** a bit more time with +1 and +5 on a running or finished timer, timers that start again by themselves, one
  key to pause or resume them all, and "Just the digits" without a frame (right-click a timer). A finished one sends a
  notification, can ring until you react, and offers Restart and Dismiss. Laps can be copied into a spreadsheet.
* **The Timers page scrolls**, cards can be renamed and given a new time in place, what is left shows as a ring, a bar
  or the filled card, and a timer closed by mistake can be brought back.
* **The clipboard window without the mouse:** type to search, the arrows choose a card, Enter pastes, Shift+Enter copies
  and Ctrl+Enter also presses Enter. 1 to 9 use the first nine clips.
* **Write and change snippets in the app:** "New snippet" on the Clipboard page, and Edit… when you right-click a text.
* **Quick note:** a hotkey (Settings → Notes) opens a box for one line that goes into the note you choose. "note: buy
  milk" in the command palette does the same.
* **Reminders you missed** while the PC was off are listed on one card, which can come back in ten minutes. A reminder
  can also run a dashboard item, open a note or start a timer.
* **Calendar:** a week view, week numbers, and the arrow keys, Page Up, Page Down and T. **Usage:** 7, 30 or 120 days, and
  a click on a bar opens that day.
* **Screen Doodle: colour and size from the strip**, without letting go of Alt, with buttons for undo, redo and clear.
  New are numbered steps (key 9), filled arrow heads, text with more than one line, and text that can be dragged
  somewhere else. Shift makes squares, circles and lines at 45 degrees.
* **Save only the drawing** as a see-through PNG, or copy just the screen the mouse is on (**Settings → Screen
  Doodle**).
* **Text Grab says that it is reading**, gives up after half a minute instead of never, and can read the same area
  again with one key. Choose the languages it looks for in **Settings → Screen Text Grab**; dark areas are read better.
* **Colour picker**: Tab changes the format (rgba, cmyk, oklch and one of your own are new), the wheel zooms, and Shift
  picks on and says how well the colours read on each other.
* **Screen Ruler measures what is under the mouse**: point at a button or picture to see its size, click to copy it.
  Alt while dragging fits the box round what is in it.
* **QR Code reads codes that are on your screen**, copies what they say and opens links. It also makes a code for your
  Wi-Fi; the password is never saved. The colours and the size of the picture can be set.
* **Window Snapper reaches the other screen.** After the last size of left or right the window goes on to the screen on
  that side, one key moves it over as it is, and a picker shows all places to click one. Your own places and
  Hyprland's gaps are in **Settings → Window Snapper**.
* **Hearing Guard tells speakers from headphones.** Each jack of a sound card is an output of its own, with its own
  calibration. **This output** in the panel marks one as speakers and gives it its own limit or mode; speakers are
  recorded but no longer count as a dose for your ears.
* **Hearing Guard nags less.** You choose how long it waits before it warns again (**Settings → Hearing Guard**), and the
  ⋯ menu gives you an hour without warnings. New there: the last 30 days, a table (CSV) of your history, and a question
  before today is reset.
* **Metadata Stripper no longer touches the picture.** JPEGs lose their metadata without being compressed again and
  keep their colour profile. Several files can be dropped at once, a photo that says where it was taken is marked in
  red, and **Open folder** shows the clean copies.
* **Ghost Vault by keyboard**: arrows, Enter, Backspace, F2, Delete, Ctrl+A and Shift for a range. Space shows a picture
  or a text in the vault's own window, with nothing written to the disk. Files can be a list with size and date, sorted
  as you like, and a folder you decrypted goes back in as a whole.
* **One set of drawn icons** in place of emoji and symbols of all sizes: in menus, buttons, side lists and labels, all as
  wide as each other, so names line up. **Settings → Appearance → Icons** has lines, filled or none, and how thick the
  lines are.
* **Shapes are yours to choose.** **Settings → Appearance** has the space between things (compact, normal, roomy), the
  shape of buttons, the lines round things and a shadow under pages. Large text no longer gets cut off in boxes.
* Changes in **Settings → Animations** no longer wait for a restart.
* **One kind of side list** in Settings, Performance, System Settings and the theme editor, with an icon for every page. The
  arrow keys move through it, the mark slides to the page you choose, and on narrow pages only the icons stay. Its
  width, its mark and icons only are in **Settings → Appearance**.
* **Every page has its name in the same place and size**, with its buttons beside it and its sentence below.
* **Settings → Appearance** was missing three options: trying a theme while editing it, saying when a text is hard to read,
  and putting theme cards in order by dragging.
* **Empty pages say what to do**, with buttons that do it: an empty dashboard, Timers, Notes, Today, the Calendar, Reminders and
  the clipboard page.
* **Settings pages are in parts**: cards with a heading that fold, listed under the page's name on the left to jump to. Settings
  that are on or off have a switch at the end of their line. **Settings → Overlay & Interface → The Settings page** has
  the long list and the tick boxes back.
* **Looks show while you choose them** in Settings: text size, the dim, shapes, icons and animations change at once. Undo changes
  puts them back.
* **Boxes can look different** (right-click a header → Look): a list, icons or tiles, a header in its colour or none,
  a colour, an icon and a see-through background. **Settings → Dashboard & Scripts** has the look, row size and header for all of
  them, and can leave out badges, hotkeys and counts.
* **Size of pages** (Settings → Overlay & Interface → Look): compact, normal, large or all of the screen, in the middle or at
  a side. Right-click an open page on the navigation bar to give just that one a size.
* **The backdrop**: dots, lines or no pattern, no glow, some of the accent colour in the dim, darker corners.
* **A clock your way**: 12 or 24 hours, seconds, five ways to write the date. With ✎, right-click an element for its colour, how
  solid it is and how it lines up; drag it to the other screen; Ctrl+Z takes changes back. New elements: the next
  reminder or event, and the battery.
* **The command palette** has an icon for every row, bold letters where your search matched, key caps and whole group names. It is
  only as tall as what it finds, an empty search has headings, and its width, rows and place are in **Settings → Overlay
  & Interface**.
* **Performance → Overview**: hold the mouse on a graph for its value and how long ago that was, drag a card by its header, and
  drag its right edge while arranging. Cards of a row are as tall as each other. Layouts for gaming, compact and everything, and your
  own can be kept. An idle network or disk no longer looks busy, and shows what the top of its graph stands for.
* **Writing notes**: buttons for headings, bold, italic, lists, tasks and links (Ctrl+B, Ctrl+I), Enter goes on with a list, Ctrl+F
  finds in the note, a word count, and the formatted note beside the text on a wide page. The list on the page shows tags and when
  a note was changed, can be dragged into order, and **Settings → Notes** sorts it.
* **The theme editor's desktop pages** have one control for each setting: a faint one is as it is, using or pinning it makes the theme
  set it, and ↺ lets go again. Colours a part takes from the theme are shown faintly. The preview fills its column.
* **The media player**: click or drag the bar to go to a place in the track, turn the wheel over it for the player's own volume,
  click the cover to show the player, and shuffle and repeat for players that have them. **Settings → Media Controls** has
  a large cover, the cover behind everything, and colours taken from it. The overlay's page is the large player.
* **Buttons, side lists and calculator keys** fade into their hover colour and give a little when pressed. **Settings →
  Animations** has a switch for it, and one that lets numbers count up when Today or Performance opens.
* **Settings**: a long warning beside a hotkey no longer pushes the switches of the page out of sight.
* **Calculator**: "20% of 80", "2(3+1)" and "2pi" work.

## 2.0.5

* **Opening Performance no longer freezes everything.** The page switched its measuring on and off hundreds of
  times a second, until the window waited for ever for a lock. The overlay covers every screen and holds the
  keyboard, so the whole computer looked frozen. It now measures once a second, as it should. System Monitor,
  Media Controls and Hearing Guard had the first half of the same mistake.
* **If Luminescent ever hangs, it starts again by itself** after about 7 seconds and writes to crash.log where it
  hung. **Settings → General → Restart when it hangs**.
* **Performance asks the graphics driver much less.** Only one thread talks to it, a driver that does not answer is
  left alone, and clocks, fan and the use of each app are read every few seconds instead of every round.
  **Settings → Performance** can switch off the graphics card, or only the use of each app. **Remember what is being
  read** finds the reading that freezes a computer, and leaves it out from then on.
* **Updates are safe against a power cut.** The new version is put on the disk before it replaces the old one, an
  empty download is refused, and the old version stays until the new one has run for 20 seconds.
* **Check my setup** in Settings → General lists what did not start, hotkeys that were refused and missing
  programs, with the command that installs each.
* **Panels snap to edges** of screens, bars and other panels (hold Alt to leave one where it is), remember their
  place for each set of monitors, and can have a hotkey that moves them to the other screen. All in Settings →
  Overlay & Interface.
* **Screen Doodle**: redo (Alt+Shift+F), a spotlight around the mouse (no hotkey until you set one), and the last
  tool is remembered after a restart.
* **Keybinds**: a Test button runs the selected keybind, and the list is readable again on Hyprland 0.57.
* The sections in Settings are grouped under four headings. **Settings → Overlay & Interface → Group the sections
  in Settings** turns it off.
* **Keep pages clear of a bar on the side** can be switched off, so dashboard boxes sit where the Python version had
  them.
* **Settings → General → Hotkeys also reach the app you are in** can really be switched off on Hyprland; it had no
  effect there before.
* With two monitors, the dashboard no longer forgets the boxes of one screen while it draws the other.
* The colour picker's loupe keeps up with the mouse.
* The Windows download has the helper program it was missing.

## 2.0.4

(2.0.3 was only a test build and never published; everything in it is here.)

* **The overlay can cover Caelestia's border and bar.** It used to be above them after a fresh open and below
  them after Caelestia restarted or reloaded. **Settings → Overlay & Interface → Overlay covers Caelestia's border
  and bar** puts it above them every time and dims the whole screen; off leaves them their room as before.
* **The overlay fills the screen over full-screen apps.** With an app or game full screen, Caelestia's border went
  away but the overlay kept its room free, or was not seen at all. The overlay, the blackboard and the cheat sheet
  now take the whole screen above it, and go back when it ends. **Settings → Overlay & Interface → Overlay shows
  over full-screen apps** turns it off.
* **Hold the blackboard key to black out everything.** A tap of Alt+G switches the blackboard on and off as before;
  held, it covers the whole screen, Caelestia's border and bar and full-screen apps included, until you let go.
  **Settings → Screen Doodle → Holding the blackboard key covers everything**.
* **What you open from the overlay is in front of it.** Keybinds, Notes, Timers and the other panels opened behind
  the overlay; they are now above it. No other program's window can be, so the overlay makes way for an app you
  start and gives it the keyboard, and steps aside while a file dialog is open.
* **Dragging boxes on the dashboard.** A dropped box flicked back to its old place for a frame and could land a few
  pixels away from where you let go. It now stays exactly where it was drawn, and is carried along when you drag it
  to the other monitor.
* **The look of the Python version is back.** Menus were a quarter too tall, text half a weight too heavy, text
  fields 20 px too short, small labels blurry, and boxes had lost the line under their title and their right edge.
  Notification cards and gradient fills have smooth corners again.
* **Sharp text on the Automation canvas at every zoom.** It was a stretched picture of the text at 100 %.
* **Esc closes an open menu**, not the overlay under it.
* The calculator's daily exchange rates no longer wake the hidden window when they arrive.
* Ghost Vault: a lock or unlock is shown the moment it is announced, not a blink later.
* `luminescent ctl` reports a failure when the app does not answer in time; it used to count as a success.
* **The tray icon shows after login.** Luminescent often starts before Caelestia's bar (or waybar), and the icon
  never came when the tray was not up yet. It now appears as soon as the tray starts, and comes back when the bar
  restarts.
* **Opening Luminescent from the app launcher is instant.** While it was already running, every start waited 3 s
  before asking the running copy to open the overlay. It now asks at once.
* **Closing the hidden main window no longer quits.** A "close window" from a bind, a window list or a dock could
  reach Luminescent's hidden window and end the whole app. Quit it from the tray or Settings → General.
* Updating from 2.0.0: its Updates page stays on "Asking GitHub…" (fixed in 2.0.1), so download
  `Luminescent-linux.tar.gz` once by hand and replace the program folder; later updates work from Settings.

## 2.0.2

* **The UI no longer freezes on Hyprland.** Luminescent's hidden main window is now pinned, so it is on whichever
  workspace its monitor shows. It used to stay on the workspace it opened on: when the monitor showed another one
  (for example a named workspace such as "gaming" at login), Hyprland stopped sending it frames and the overlay,
  panels and notifications stopped drawing while `ctl` still answered. A config reload pins a window that is
  already open.

## 2.0.1

Fixes from the 2.0 audit, most of them for a desktop with two monitors and a bar on the left (Caelestia).

* **Pages show on every monitor.** Automation and most module pages (Calculator, Notes, Timers, Snippets, System
  Monitor, Performance, System Settings, Media, Hearing Guard, Today, Usage, Calendar) were blank when the overlay
  opened on a monitor that does not start at the left edge of the desktop.
* **Bars on the left and right are respected.** The overlay lays itself out in the space Caelestia's bar and border
  leave free, so dashboard boxes no longer jump 60 px to the side when grabbed and menus open where you click.
* **No more socket calls while dragging.** The list of screens is kept and refreshed when monitors or the config
  change, instead of asking Hyprland on every frame, so panels and boxes follow the mouse without stutter.
* **Dashboard dragging** keeps the grabbed point under the mouse from the first frame, with no flicker. With the grid
  at 0, boxes line up with their neighbours (hold Alt to place freely), Shift keeps a move on one line, and the
  arrow keys nudge the selected boxes (Shift: by the grid). Turn it off with **Settings → Dashboard & Scripts →
  Line boxes up while moving them**.
* **Tool panels are normal windows** on Hyprland again: SUPER + drag moves them, they cross to the other monitor and
  their place is saved after a move. Double-click a panel's header to reset its size; right-click it to move it to
  the other screen. **Settings → Overlay & Interface → Tool panels are normal windows** goes back to layers.
* **Settings → Updates works.** The list of releases loads again (it waited for ever), and Update, Reinstall and
  Downgrade do something. The notes are shown as Markdown with Show all, the page says when it last asked GitHub,
  gives up after 20 s with a Try again, links the full changelog, and can **Skip this version**.
* **Smoother doodles.** Every mouse movement is used, and strokes are smoothed into curves while you draw, so a quick
  circle comes out round. **Settings → Screen Doodle → Stroke smoothing** (0 is the old straight lines), a separate
  value for Performance mode, and **Use every mouse sample**.
* **Right-click menus** are as wide as their entries, submenus line up with the other entries and open on hover,
  Remove and Delete are red, and hotkey hints show on the right.
* **Rounded corners** on the Settings, System Settings and Performance pages and the Ghost Vault, like Themes.
* **No gap next to Caelestia's border.** The dim reaches the edge and follows the rounding of Caelestia's border.
  **Settings → Overlay & Interface → Fit the dim to Caelestia's border**.
* **Automation** shows a Turn Automation on button when it is not running, a hint on an empty workspace, and a map of
  big workspaces in the corner (**Settings → Automation → Show a map of big workspaces**).
* **A real font picker** for the theme's font and Caelestia's six fonts: search, Sans, Serif, Mono and Nerd Font
  filters, favourites and recent fonts, every font shown in itself. **The theme's font is now used** for the whole
  interface when it is installed.
* **Every mouse button can be bound.** The keybind recorder hears any button by its own number, with Ctrl, Alt,
  Shift or SUPER held, says what it heard and warns when the button is already used. The list of "Extra button"
  names is gone.
* **Hold Alt to draw** stops quicker when Alt comes up, and the log says it once per hold.
* `crash.log` keeps its last 200 lines.

## 2.0.0

**Luminescent is now a native app.** Every part was rebuilt in Rust, so there is no Python, no Qt and no
interpreter any more: it starts in a few milliseconds, needs a fraction of the memory, and stays quiet while
nothing is on screen. The Linux download is a sixth of the size of 1.9.21's. Everything 1.9.21 does is still here,
with the same settings, files, hotkeys, themes, dashboards, notes and automations, so you can go back and forth.

* **Linux only for now.** 2.0.0 has a Linux download only; the Windows download follows in a later 2.0.x. On
  Windows, stay on 1.9.21 until then: its updater sees 2.0.0 but has nothing to install, and nothing breaks.
* **Updating from 1.9.x works as always**: tray → Update now, or Settings → General → Updates. Windows and Linux
  downloads keep their names and their folder layout.
* **Your setup is backed up first.** The first start of 2.0 zips settings.json and your whole data folder (not the
  Ghost Vault) into `data/backups/before-2.0-<date>.zip` before it writes anything, then checks every file can be
  read and tells you about any that can not. To go back, install 1.9.21 from the releases page, or restore the zip
  with Settings → General → Backup.
* **Bring your setup over**: a fresh data folder offers to copy settings and data from a folder you pick, for
  example the one a source checkout of 1.9 used.
* **Settings → General → Updates** lists every release with what changed, and can update, reinstall or go back to
  an older one.
* **Luminescent lists itself in app launchers** again (Start menu on Windows), with its icon, and keeps the entry,
  Run at login and the file manager's Strip metadata pointing at the program after every update.

Also new or changed since 1.9.21:

* **Shades keep your colour.** Changing Background (or any main colour) in the theme editor used to turn the headers,
  frames, card hover and muted text a dull grey. They are now darker or lighter shades of the same colour, and the
  text stays easy to read. Turn it off with **Settings → Appearance → Keep my colour in the shades**.
* **Enter saves and closes** in the theme editor, the colour picker and every edit dialog. In a big text box Enter
  is a new line and Ctrl+Enter saves. Esc still asks first when something is unsaved. Turn it off with
  **Settings → General → Enter saves and closes**.
* **GIF speed** for every GIF the app plays itself, from 0.25x to 4x, or Pause (**Settings → Appearance → GIF speed**).
  A picture box can have its own speed in its options. GIFs behind the overlay and behind themes now play too; Pause
  keeps them still.
* **Doodles no longer block your clicks.** After drawing, clicks outside drawing mode could keep landing on the
  doodle canvas on Hyprland until every doodle was deleted. They now go through to what is below the moment drawing
  ends. The dims and the Performance HUD got the same fix when click-through is switched.
* **SUPER + drag no longer moves the overlay** on Hyprland and other Wayland desktops that allow it (Sway, river,
  KDE). The overlay, the doodle canvas, the screen dims and the gaming HUD are now drawn as a layer of the desktop
  instead of as windows, so window binds can not move or shrink them and clicks go exactly where they should. The
  HUD shows over full-screen games. Turn it off with **Settings → Overlay & Interface → Draw the overlay as a desktop
  layer**.
* **Every overlay window is now a layer of the desktop there too**: notifications and toasts, warnings, reminder
  pop-ups, panels (Notes and the rest) and the edit mode's anchor bar, the command palette, the hotkey cheat sheet,
  questions like "Delete this note?", the colour picker, ruler and text grab, and System Settings' Identify numbers.
  Panels still move by dragging their header and remember where you left them. The palette and questions show above
  everything, and the palette takes your typing the moment it opens. **Frosted (blurred) background** blurs the
  overlay through a Hyprland layer rule that Luminescent adds while it runs (nothing is written to your config), and
  leaves notifications and panels sharp. The same setting turns all of this off.
* On Sway and other desktops without Hyprland the overlay now opens on every screen.

## 1.9.21

Workspaces only (System Settings → Workspaces).

* **The screen slides the way you pressed. Always.** On workspace 1, Ctrl+Super+Left goes round to 4 and now comes
  in from the left; Right on 4 comes in from the right. Hyprland picks the side from the workspace numbers alone,
  which is why going round looked backwards. Luminescent now tells it the direction for every key press.
* **Up and Down slide up and down, no fade.** Going round from the first set to the last used to fade. It now
  slides from the top for Up and from the bottom for Down, every time.
* **Named workspaces (like "gaming") are part of the round.** With sets on, the arrow keys skipped them, so a
  window on "gaming" could not be reached without switching sets off. They now come after the last workspace of
  the set: 1 2 3 4 gaming, then round. A new switch turns this off.
* **Switching sets on leaves your windows where they are.** A workspace whose number now belongs to the other
  monitor used to be moved over there with its windows. It now stays on its screen and gets that monitor's number
  for the same spot (workspace 4 on the second monitor becomes 12).
* **The page is rewritten.** Sections for your workspaces and the keys, how many, what happens at the end of a
  set, the animation, more keys and extras, each with a line saying what it does. Everything is greyed out while
  sets are off. The six "going round looks like" choices became two plain ones: what happens at the end (go
  round, carry on into the next set, stop) and how switching looks (slide the way you pressed, fade, no
  animation, leave it to Hyprland). Old settings are carried over.

## 1.9.2

* **Workspace sets** (System Settings → Workspaces):
  * **Ctrl+Super+1…9** go straight to that workspace of the set you are in (a new switch, off until you tick it).
    On the second monitor's second set Ctrl+Super+2 is workspace 14. With Shift the active window goes along.
  * **First monitor**: pick which monitor gets workspace 1 instead of leaving it to Luminescent.
  * Plugging a monitor in or pulling one out works the sets out again by itself.
* **Notes: Undo after deleting.** Deleting a note no longer asks "This cannot be undone": it goes at once and the
  list shows **Undo** for 12 seconds, which puts it back where it was with its to-do reminders. Deleting from a
  sticky note's menu while the Notes panel is closed still asks first.
* **Back to the theme before.** A new command in the command palette that switches to the theme you had before
  this one. Run it again to swap back.
* **Placeholders in text snippets** (Settings → Clipboard, off until you tick it): `{date}`, `{time}`,
  `{datetime}`, `{weekday}` and `{clipboard}` (what was copied before) are filled in when a text snippet is used.
  Other braces are left alone, so code snippets are safe.
* **Themes:** the theme editor shows a red line under Desktop wallpaper when the file is gone.

## 1.9.1

* **Workspace sets work with more than one monitor.** Every monitor now has its own sets (System Settings →
  Workspaces → "Every monitor has its own sets", on by default): with 2 sets of 4 the first monitor has workspaces
  1-8 and the second 9-16. Before, both screens shared 1-8, so Ctrl+Super+Right could throw you onto the other
  monitor, which also looked like the screen sliding the wrong way. The first monitor is the one your Hyprland
  config already gives workspace 1 to, else the leftmost, and the page shows which numbers each monitor gets.
  * A workspace that sits on the wrong screen is brought back to its own monitor instead of pulling you over.
  * "Keep every workspace" puts each one on its own monitor (before, all of them on whichever screen had the focus).
  * On a named workspace like `gaming`, the keys take you back to the workspace you were on.
  * Going round from the last set to the first with Up / Down fades instead of sliding backwards.
  * A fade from going round no longer sticks to the next key press when you press quickly.
  * Changing a setting reuses the keys it already has instead of removing and adding them again.
* **Fixed:** a click on the overlay just as it closed or rebuilt showed "Luminescent error" and rebuilt the overlay.
* **Fixed:** hotkeys could fail to come back when Hyprland reloaded its config twice in a row.

## 1.9.0

* **Performance, a new module.** A window full of widgets for everything your computer is doing. Open it from the
  tray or the command palette, give it a key, or add it to the overlay's navigation bar.
  * **Overview**: widgets for the processor (usage, every core, clock, temperature), memory and swap, every GPU (load,
    VRAM, temperature, power, clocks, fan, video engine), VRAM with the apps using the most of it, the top apps by
    CPU / RAM / GPU / VRAM / disk, disks with the space left on each drive, network, every temperature sensor,
    battery and system. **Every widget can be edited**: pick which numbers, bars, rings and graphs it shows, which
    GPU, how many apps and what they're sorted by, filled / line / bar graphs, how much history (30 s to 15 min),
    graph size, colour and width. Add as many as you like, move, widen, duplicate and remove them, 1 to 4 columns.
  * **Processes**: every app and script with its icon and how much CPU, memory, **GPU and VRAM** it uses, plus disk,
    threads, priority and user. Grouped by app, searchable, sortable, with the busiest cells tinted. Scripts show what
    they run (`python · bot.py`) and Windows programs under Wine show their real name. Right-click to end it, force
    quit, set its priority or the CPU cores it may use, open its folder or copy its command line.
  * **Boost**: power mode or plan, CPU governor, energy preference, boost clocks, top speed, swappiness, file cache
    pressure, transparent huge pages, NVIDIA power limit and persistence mode, AMD performance level, Hyprland
    animations, blur, shadows and direct scanout. On Windows: the processor's top and lowest speed, Game Mode,
    transparency, animations, background apps, Game Bar recording and adding the Ultimate Performance plan. Also
    free cached memory and empty the thumbnail cache / temporary files.
  * **Game mode**: one switch or key for the fastest power mode, no desktop effects, do not disturb and the gaming HUD.
    It can lower the priority of apps you pick (browsers, Discord…), close others, and **start by itself** when a game
    from your list runs. Everything goes back when it stops, even after a crash.
  * **Alerts & rules**: a notification when the CPU, memory, VRAM or a temperature stays too high, one app runs
    away, a drive is nearly full or the battery is low. Rules give an app the same priority and cores every time it
    starts.
  * **Startup apps**: switch off what starts when you log in (autostart entries on Linux, Run and the Startup folder
    on Windows).
  * **Gaming HUD**: a small readout of CPU, GPU, temperatures, VRAM, RAM, power, network, the time or the battery in a
    corner of the screen, on top of games. Clicks go through it.
* **The GPU in the System Monitor shows real numbers.** With a Ryzen that has graphics built in (like the 7600X's
  Radeon 610M) next to a graphics card, it read the built-in GPU, which sat at 0 % with 0 / 0 GiB of VRAM. It now
  reads the graphics card (an NVIDIA card through nvidia-smi, or the AMD / Intel GPU with the most VRAM), and small
  VRAM sizes show a decimal.
* **Workspace sets** (System Settings → Workspaces, Hyprland). Split your workspaces into sets of any size:
  Ctrl+Super+Left / Right go through the set you're in, **Ctrl+Super+Up / Down jump to the same workspace in the
  next or previous set**. Going round from 4 to 1 no longer slides left while you pressed right: pick a fade, a
  vertical slide, no animation, stopping at the ends or carrying on into the next set. Optionally Ctrl+Super+Shift
  takes the active window along and Super + scroll goes through the set too. Every workspace of every set can be
  kept so it's there before anything opens on it, and Caelestia's bar is set to show the set you're in. It all runs
  inside Hyprland, so the keys answer instantly, and it comes back after a config reload.

## 1.8.4

* **Edit any keybind.** ✎ (or **Edit…**) on a Hyprland bind now changes what it runs as well as its keys, both
  saved in one go. Your own keybinds already opened the full editor; Luminescent's hotkeys still change their keys.
* **"Works while other keys are held".** A new switch on your own keybinds: the bind also fires while you hold
  other keys, Ctrl or Shift. Walking (W) and sprinting (Ctrl) in Minecraft and pressing a side button for a
  hotbar slot now works. On Hyprland this uses its ignore-modifiers bind; on Windows only the bind's own keys are
  checked.
* **Every mouse button.** Clicking the mouse box picks up any button Qt can see (up to 24 extra buttons, not only
  the first four), and the list goes up to Extra button 12, for gaming mice like Logitech's with thumb and DPI
  buttons. A key with no name (some mice send their extra button as a key) is recorded by its number,
  e.g. Key 191, and media keys like XF86AudioPlay can be typed.
* **Media & shortcuts** is a new "Does" choice: play / pause, next and previous song, stop, skip 10 s forward or
  back, next and previous video (YouTube Shorts, TikTok, Reels), video full screen, volume up / down / mute and
  microphone mute. "Change the volume" keybinds you already have keep working and open as these.
* **New reminder pop-up.** A rounded card in your theme with the reminder, when it repeats, Snooze with a choice of
  5 minutes to an hour, Done and ✕, and a line that runs out when it closes by itself. It rises into place
  instead of just appearing. With the pop-up on, a reminder no longer also stacks a second Luminescent card in
  the same corner (the desktop notification for your history still comes).
* **Round corners in Settings.** The square corners of the top and bottom bars stuck out past the rounded border
  of the overlay's panel. Every page in the panel is now cut to its rounded shape, System Settings too.
* **Windows open where they should with two monitors.** Hyprland sometimes holds on to a new window for most of
  a second and ignores moves meanwhile, so panels like Keybinds always ended up at the same spot on the other
  monitor whatever "Panels like Notes open" said. A new window is now checked for 2.5 s and put back each time
  it is not where it should be.

## 1.8.3

* **Sleep and login times in System Settings.** Power is now **Power & sleep**: how long until the login screen shows,
  the screen goes off and the computer sleeps. With Caelestia these go in its own idle settings and work straight
  away, along with showing the login screen on sleep and staying awake while something plays or while plugged in. They
  also work with hypridle and GNOME. On Windows there is also hibernate, asking for the password after sleep, and what
  the lid, power and sleep buttons do. On Hyprland you can pick whether the mouse and keyboard wake the screen.
* **New pages.** **Date & time** has the time zone, setting the time automatically and, on Windows, the 12 or 24 hour
  clock and first day of the week. **Network & system** has Wi-Fi, Bluetooth and the computer's name on Linux, and on
  Windows notification banners, clipboard history, Game Mode, Game Bar recording, recent files, the Sticky Keys prompt
  and snapping windows. There are a few more Hyprland switches under Windows & desktop too.
* **Going back from a moving wallpaper works.** Switching from a theme with a video or Wallpaper Engine wallpaper to one
  with a picture changed everything but the wallpaper when Caelestia draws it, because the video kept playing on top.
  It now stops, also if it was started before Luminescent last restarted. A theme with no wallpaper of its own stops
  it as well, and on Windows a picture now closes what Wallpaper Engine is showing.
* **Reminders look right.** The big gaps between lines are gone (they grew with the window). The editor is now three
  tidy cards (Reminder, When, How it tells you), uses the whole width of the page and says so when there are no
  reminders yet.
* **Calendar**: a repeating event's date removed in Atlas (1.0.3 or newer) no longer shows here.

## 1.8.2

* **System Settings, a new module.** The computer's own settings in one place, on Linux and Windows. Open it from
  the tray or the command palette, give it a key, or add it to the overlay's navigation bar.
  * **Displays with a picture of your monitors.** Every screen is drawn where it is; drag one to move it and it
    snaps neatly against the others. Pick the resolution, refresh rate, scale, rotation, main display, variable
    refresh or mirroring, or switch a screen off. **Identify** shows each screen's number on the screen itself.
    Every change asks "keep these?" and goes back by itself after 15 seconds if you don't answer, so a screen that
    goes black comes back. **Copy as config** gives you the lines to keep it for good.
  * **Brightness for real monitors** over DDC/CI (no more digging through the monitor's own buttons) and laptop
    screens, plus **night light** with presets.
  * **Mouse, touchpad and keyboard**: pointer speed, acceleration on or off, natural scrolling, left-handed, scroll
    speed, focus follows mouse, hide the cursor, cursor style and size, key repeat speed and delay, layout.
  * **Windows & desktop** on Hyprland: gaps, borders, rounded corners, opacity, dimming, blur, shadows, animations,
    tiling layout and VRR, all live as you drag the sliders.
  * **Explorer & taskbar** on Windows: file extensions, hidden files, taskbar on the left or centre, the search
    box, seconds on the clock, End task on right-click and more.
  * **Appearance** (dark mode, text size, animations, font smoothing), **Power** (power mode or plan, screen off
    and sleep times on Windows), **Sound** (pick the speakers and microphone, volume) and **This computer**
    (processor, graphics, memory, disk, uptime) with Copy all.
  * Hyprland forgets changes made while it runs when its config reloads. **Keep my changes** (on by default) puts
    yours back after a reload and when Luminescent starts; **Back to my Hyprland config** undoes them all.
  * In the command palette: System settings, Display settings, Identify monitors, Night light on / off and each
    power mode.

## 1.8.1

* **Keys for themes.** Give any theme a key of its own (theme editor → General → KEY) and press it anywhere to switch
  straight to that theme. Next to the **Next theme** key there is now a **Previous theme** key too (Settings → Overlay
  & Interface), and both are in the command palette and the automation Switch theme step.
* **Theme wallpapers work with Caelestia.** Luminescent used to start its own wallpaper program (swaybg) under
  Caelestia's, so which picture you saw was down to luck, and restarting Caelestia shuffled them again. Old copies
  were also left running. Now, when Caelestia draws your wallpaper, the theme's picture goes to Caelestia itself and
  the stray copies are stopped.
* **Caelestia's colours follow the switch.** The wallpaper goes on first and the theme's colours after it, so a theme
  with its own colours always ends up with them. A theme without colours of its own now gets the colours Caelestia
  makes from its wallpaper, instead of old ones from before you changed wallpaper.
* **Switching quickly is safe.** Press a theme key a few times in a row and the last theme you picked is the one you
  end up with, wallpaper, colours and all.
* A theme whose wallpaper file has gone missing now says so, instead of quietly leaving the old one up.

## 1.8.0

* **Window borders with the theme.** A new **Window borders** page in the theme editor (under DESKTOP, with
  Hyprland) sets the line around every app's window: one colour for the window you're using, or two in a gradient
  with an angle, and another colour for every other window. **Use this theme's colours** fills them in from the
  theme's accent and border colour in one click. A theme that leaves them unticked keeps your Hyprland config's own
  colours, and switching to it, or quitting Luminescent, puts those back. Editing your Hyprland config no longer
  wipes them either: they go back on after Hyprland reloads.

## 1.7.0

* **Caelestia's colours make sense now.** All 110 of them are sorted by what they do on screen (main accent,
  second and third accent, backgrounds and surfaces, text and icons, outlines, good and bad, terminal, the colours
  other apps take), each with a plain name and where it shows, for example "Button background: the background of
  most buttons, toggled icon buttons and the slider tracks". Fold the groups you do not need, search by name, by
  where it shows or by #hex, or search "green" to find every colour that *looks* green whatever it is called.
  Hover a colour and it lights up in the preview; click anywhere in the preview to jump to the colour used there.
  The preview is bigger too: the bar, a dashboard drawer, the launcher, notifications, a terminal and the colours
  btop, cava, Zed and Qt apps get.
* **Whole schemes in a few clicks.** Quick tools for Caelestia's colours, the theme's own colours and the terminal:
  * **Main colours**: pick an accent, a background and text (and a second accent, a third, success and error if
    you like) and every other colour is made from them, with real lighter and darker steps, so a white theme still
    has cards, borders and quiet text a few shades apart instead of everything being #FFFFFF.
  * **Harmony**: colours that go together around your accent (matching, opposites, three-way, split, one colour,
    pastel, neon).
  * **From a picture**: the colours of your wallpaper or any picture; click one of them to make it the accent.
  * **Surprise me**: a random scheme that still works. Press Again until you like one.
  * **Adjust all**: sliders for every colour at once: hue, brightness, contrast, colourfulness and warmth.
  * **Follow the accent**: make every green (or any other hue, or every colourful colour) take your accent's hue.
  * **Add variance**: colours that came out the same get a few steps between them.
  * **Light ⇄ dark**: a light scheme from a dark one, or the other way round.
  Every tool shows the colours before and after side by side, lets you choose which groups it may change, and is
  one step to undo.
* **Undo, redo, favourites and recent changes** in the theme editor. ↶ and ↷ at the bottom (Ctrl+Z, Ctrl+Shift+Z or
  Ctrl+Y) step back through every change. **Recently changed** shows old → new for each change with a button to put
  just that one back, and is kept with the theme. Star any colour to pin it at the top.
* **Caelestia's apps follow too.** When a theme gives Caelestia its colours, Caelestia now also re-colours the apps
  it themes (the terminal, btop, GTK and Qt apps, Discord, Spotify...), the same as when it switches scheme itself.
  Before, only the shell changed. Settings → Caelestia & Glass can turn it off.
* **The terminal really changes now.** Setting the terminal colours did nothing for three reasons, all fixed:
  "your own terminal follows the theme" was off, kitty.conf had the include line with a typo
  (`luminescent-theme.con`), and fish loads Caelestia's terminal colours at the start of every shell, painting over
  whatever kitty.conf says. The Terminal page now has a **Where your terminal gets its colours** card that says
  what is in the way and puts it right (the kitty.conf typo is fixed in place, with a copy kept first). With the
  option on, the theme's colours also go into the file Caelestia's fish config loads, and to every terminal that
  is already open, as soon as you save.
* **More for the terminal**: colours in groups (basics, accents 16 to 18, normal, bright) with the quick tools,
  "All from the theme" and "Same as Caelestia's"; the start-up picture's height, the space around it and where it
  goes (left, above, right); a **start-up text** (or take your current fish greeting's), its colour, and an **info
  box**: your own fastfetch setup, none, or Luminescent's, where you pick which lines show (distro, kernel, memory,
  CPU, GPU, battery, colour dots...), their labels and colours, as a box or plain lines.
* **Narrow terminals stay tidy.** Below a width you choose (90 columns to start with), the start-up leaves the
  picture out, puts a smaller one above, or shows only the text, so four terminals side by side no longer wrap
  into a mess. Luminescent does this with its own `conf.d/luminescent-greeting.fish`; your fish_greeting file is not
  changed, and the file goes away when the theme turns the start-up off.
* **Glass for any of Luminescent's windows**: tick which ones (panels, Notes and sticky notes, notifications,
  dialogs, the big warnings) and how see-through they are, per theme, with **Make these the default for every
  theme**. The blur strength is labelled as what it is: one setting for the whole desktop, since Hyprland can only
  turn blur on or off per window.
* **Fix: the colour picker works on both monitors.** The frozen picture of the second monitor opened on the first
  one, a little way down, so the other screen could not be picked from and a strip of the wrong picture showed at
  the top. Each monitor now gets its own, right in its corner. Enter picks the colour under the mouse on whichever
  monitor it is, and no magnifier is left behind on the other one.
* **Fix: doubled gaps after turning the Caelestia extras on or off.** Restarting Caelestia left the old shell
  running next to the new one, so every gap and the space for the bar were reserved twice (windows and the
  overlay's page switcher sat further in than they should). Now every Caelestia shell is stopped first, whichever
  folder it runs from.

## 1.6.0

* **Fix: panels open where they should.** Notes, the calculator and every other panel ignored Settings → Overlay &
  Interface → Panels like Notes open and all sat in the same corner. Hyprland was quietly ignoring every move of a
  pinned window, and the first move came before it had finished placing the window. Panels now open in the middle
  of the screen with the mouse, next to the mouse or where you left them, as you choose, on every monitor, and
  pop-ups (names, confirmations, the colour picker, the theme editor) open in the middle of the screen with the
  mouse. Dragging a panel works the same way.
* **Your whole desktop changes with the theme.** The theme editor has a new DESKTOP group:
  * **Caelestia look**: how see-through Caelestia's panels and sidebar are, rounding, spacing, text size, the screen
    border, fonts (the big one is the lock screen clock), the dashboard picture, the power menu picture (shut down,
    reboot, log out) and how fast they play, the logo, the "no notifications" pictures, the lock screen (wallpaper or
    a blur of the screen, logo colours, notifications), which dashboard pages show, and the desktop clock and
    visualiser. Tick a setting to have the theme set it.
  * **Caelestia extras**: a picture or GIF in place of the lyrics on the dashboard's media page, and a picture or
    GIF behind the lock screen, with how much it is blurred.
  * **Glass**: how see-through every app is (focused and not), the blur strength, and frosted glass for
    Luminescent's own panels and notifications.
  * **Terminal**: every terminal colour, how see-through kitty is, and the picture fastfetch shows when a terminal
    opens.
  Anything a theme leaves alone stays as it is, or goes back to what it was before another theme changed it.
* **Glass for Luminescent's panels and notifications**: Settings → Overlay & Interface → Glass panels and
  notifications blurs what is behind Notes, the other panels and notifications (or set it per theme).
* **Every other app**: Caelestia & Glass → Glass can now make every app see-through, focused and not, besides the
  apps with a row of their own, and **Add the app I click next** adds a window by clicking it.
* **Lock the screen**: a button on the dashboard, a tray entry, a command palette action and a hotkey open
  Caelestia's lock screen.
* **A better gradient editor**: every colour of a gradient is listed with its hex code and place (type or nudge
  them), **＋ Colour** adds one in the biggest gap, arrows set the direction in one click, and **Ideas** offers
  gradients worked out from your colour. A solid colour turned into a gradient starts with a second colour that goes
  with it, and the ◐ next to every theme colour makes it a gradient at once.
* **Pictures and GIFs on the dashboard**: ＋ Add → Picture or GIF. Right-click it for its frame (a panel, just a
  border or nothing), how it fills the box, its corners, how solid it is and a title bar. Drag it anywhere, resize
  it from its edges.
* **Smoother theme changes**: the old look fades into the new one without the screen flashing in between, open
  panels fade too, and the Themes page stays where you scrolled to instead of jumping to the top.
* **Updates in Settings**: with more than six releases, the newest five show and the rest are behind Show more.
* **Fix**: panels no longer keep an empty strip along their bottom edge after opening.

## 1.5.2

* **Caelestia colours in every theme**: the theme editor has a new Caelestia colours page with every colour of
  Caelestia's scheme. Set any of them for that theme, or Match Caelestia to this theme in one click, and they go
  into Caelestia whenever you switch to it, with a live preview of the bar and launcher. Switching to a theme
  without any puts Caelestia's own colours back, and if Caelestia remakes its scheme (a new wallpaper) the
  theme's colours go back on top.

## 1.5.1

* **Panels and pop-ups open where you are**: a panel opened by its hotkey goes to the middle of the screen with
  the mouse (Settings → Overlay & Interface → Panels like Notes open; "Where I left them" still keeps your spot,
  but never on another monitor or half off the screen). Questions like "Name:", confirmations, the colour picker
  and the theme editor open in the middle of the screen with the mouse too (or of the window that asked, when the
  mouse is on it). New timers, new sticky notes and snapping use that screen instead of always the primary one.
* **Theme folders in any order**: drag a folder's header (Built-in and My themes too), or right-click it → Move
  up / down / to the top / to the bottom. Right-click a theme → Move earlier / later orders the themes inside it.
* **Rounder hover effects**: the ✕ and other icon buttons are round, so the ✕ in a corner no longer pokes out of
  the window when you hover it; small buttons, menu rows and list rows always have rounded corners (unless the
  theme's corner radius is 0); dashboard rows sit inside their box's rounded corners.
* **Colour picker buttons**: Cancel and Done lost their look when the picker was opened from a colour swatch (the
  Caelestia & Glass colours, the theme editor): Done showed black text on a dark button. Fixed.
* **Every dialog in Luminescent's look**: the vault password and recovery key, the keybind editor, the dashboard
  item editor, Hearing Guard calibration, automation variables and the date picker were plain system windows.
* **Disabled buttons look disabled** (a greyed accent button no longer looks clickable), and so do disabled
  fields and check boxes.
* **Tidier fields**: numbers and times in spin boxes are no longer glued to the left edge, date fields with a
  calendar have a proper arrow, drop-down lists have rounded rows, and the reminders editor fits the settings page.
* **Long names end in "…"** on the dashboard instead of being cut off mid-letter.
* **Clipboard page**: when the snippets folder does not exist yet it offers to make it (or pick another one).
* **Notes** has a ＋ next to its search for a new note.

## 1.5.0

* **A new colour picker everywhere** (themes, folders, settings, Caelestia, Snippets): a saturation / brightness
  square, a hue strip, the colour you started with next to the new one (click it to go back), a hex box that also
  takes rgb(…), hsl(…) and colour names, copy, an eyedropper (Luminescent's screen colour picker), how readable
  text is on it, and rows of recent picks, this theme's colours and basics. Arrow keys nudge it.
* **Gradients**: any colour of a theme can be a gradient. Open a colour, switch to Gradient, click the bar to add
  as many colours as you like, drag them to move them (down off the bar to remove one), pick Linear, Radial or
  Sweep and the angle, or start from a preset. Backgrounds, cards, headers, buttons, sliders, borders and the
  page switcher draw them.
* **The theme editor, rebuilt**: bigger, rounded, and in three columns you can resize by dragging the lines
  between them: the parts of the theme, that part's settings, and a live preview. Every module, the notifications
  and the on-screen warnings can now have a whole look of their own (an accent, or any of the colours, each one
  plain or a gradient, and their own corner radius) instead of only an accent. "Copy the look of…" and "Match
  all its colours to it" make that quick.
* **Notifications, redone**: the accent sits inside the card (a soft glow, a stripe, a line along the top, an
  outline or none) instead of a bar that poked out of the corners, and long messages are never cut off: the card
  grows to fit (very long ones show "Click to read it all"). Hover for ✕, right-click to copy the text, errors get
  a red accent. Settings → General has where they appear, width, accent style, how long they stay, how many at
  once, background opacity, text size, the icon, and Show a notification to try it. Their colours are in the theme
  editor. On-screen warnings grow and scroll the same way.
* **Message boxes and questions** (delete?, rename…, errors) in Luminescent's own rounded look; long text scrolls.
* **Settings**: a ☆ on every section (on hover) pins it to the top of the list. Module pages have buttons that do
  what their hotkeys do (open the panel, pick a colour, new timer…), or Turn it on when the module is off.
* **Sliders jump to where you click**, and **the mouse wheel scrolls the page**: a number box, list or slider only
  takes the wheel after you have clicked it, so scrolling down a page no longer changes values on the way past.
* **Dashboard → Add here → Page** (and the navigation bar) now has Hearing Guard, System Monitor and Media.
* **Hearing Guard**: a Record mode that only keeps the readings (no warnings, nothing turned down); Headset's own
  volume, for headphones with a volume of their own, so the estimate follows it (and calibrating takes it into
  account); volumes past 100 % are handled and the cap goes up to 150 %. The Today graph has a dB scale, the limit
  line, finer bars on a short day and the time, level and listening time on hover; the Week graph always shows the
  100 % line and the numbers on hover.
* **Caelestia & Glass → Colours**: every colour of Caelestia's scheme can be changed and applied (a backup
  first). Keep them for that Caelestia scheme (they come back whenever Caelestia uses or remakes it) or for a
  Luminescent theme (written into Caelestia whenever that theme is applied). Caelestia draws its colours flat, so
  gradients can not go into its scheme.
* **Fixes**: a module panel's own accent no longer turns back into the theme's when it goes into edit mode or
  changes opacity; typing invalid JSON in a Caelestia list field no longer throws an error; reminders and dose
  warnings show a Luminescent card as well as the desktop notification when that is the notification style.

## 1.4.0

* **Updates you can see**: Settings → General → Updates shows your version, a Check for updates button and every
  release with Update, Reinstall or Downgrade. A new version also shows as a chip on the overlay.
* **Keybinds, reworked**: every row has ✎ (change keys) and ✕ (remove). Luminescent's own hotkeys change right
  there instead of in Settings. **New keybind** binds keys to opening an app, running a command, any Luminescent
  tool, the volume or other keys, while Luminescent runs. A "My keybinds" filter lists them.
* **Mouse buttons**: side, middle and extra mouse buttons (a Logitech mouse's back and forward buttons...) work
  as keys: click the box in the keybind window with the button, or pick it from the list. Ctrl + a side button
  works too. Linux only.
* **Caelestia & Glass** (new tool): every file in ~/.config/caelestia as a form with switches, numbers and
  colour swatches (or as text), saved with a backup in data/caelestia-backups; Caelestia's colour scheme and
  wallpaper with Make a Luminescent theme from it; and per-app glass: how see-through each app is when focused
  and when not, blur on or off, and Hyprland's blur strength. The glass rules are added while Luminescent runs
  and come back after a config reload; your config file is not changed.
* **Calendar page** (add it under Settings → Overlay & Interface → Navigation bar): a month with dots on busy
  days and each day's Atlas events, Atlas tasks and your Luminescent reminders.
* **Atlas Sync**: your current theme goes to Atlas (Atlas → Settings → Follow Luminescent's theme switches to it),
  themes made in Atlas come here as "Atlas: …", and Atlas's events and tasks come over with every sync. This PC
  then gives you notifications for them like the phone does (Settings → Atlas Sync).
* **Ten new themes** in a More themes folder: Caelestia, Catppuccin Mocha and Latte, Tokyo Night, Gruvbox, Nord,
  Rosé Pine, Dracula, Everforest and Material You.
* **Animation style**: Settings → Animations → Style: Caelestia (things glide with a little overshoot and panels
  rise into place), Smooth or Snappy. **Hover effects**: cards and dashboard boxes light their edge under the mouse.
* **More things for the overlay's edit mode** (✎ next to ✕): running timers, the next reminder, now playing,
  CPU and memory, a greeting with your name and your own text. Your own text and the greeting are edited with
  right-click.
* **Automation**: the drag selection box and selected nodes look like the Dashboard's.
* Clock, chips and every other overlay element stay out of the way of the Automation page.

## 1.3.0

* **Fix**: Notes (Alt+N) and the other panels open on the screen with the mouse, at the same spot they had on
  their old screen, instead of wherever they were last saved (often another monitor). Sticky notes stay put.
  Settings → Overlay & Interface → Open the overlay on: The primary screen keeps the old behaviour.
* **Panels like Notes open**: Settings → Overlay & Interface picks where: where you left them, in the middle of
  the screen, or next to the mouse.
* **Fix**: letting go of Alt (the Doodle key) no longer moves the mouse onto another window.
* **Fix**: holding the draw key with nothing drawn yet could leave the Doodle tool strip unclickable.
* **Doodle: start with a tool**: Settings → Screen Doodle → Start drawing with picks the tool every time you hold
  the draw key (pen, highlighter, shapes, text), or keeps the one you used last.
* **Edit the overlay's layout**: ✎ next to the ✕ lets you move the logo, title, clock, date and status chips anywhere
  on any screen, add more, duplicate them, resize them and freeze them in place (right-click).
* **Fix**: automation notifications no longer come with an error, and a hard crash now leaves its details in
  data/crash.log.
* **Atlas Sync**: swaps notes and timer time with the Atlas app over Wi-Fi. Press Let Atlas connect (tray, command
  palette or Settings → Atlas Sync), then type the address and code into Atlas → Sync. Atlas shows every change
  before anything is written.
* **Fix**: the "wrapped C/C++ object of type QWidget has been deleted" error that could leave the overlay empty and
  stop Restart from working. Windows that vanished before Hyprland placed them no longer break every later window,
  and the overlay rebuilds itself if a page gets into a bad state.
* **Stays up when a part fails**: a module that keeps failing is switched off until the next start, Restart always
  works, and after two failed starts Luminescent starts in **safe mode** (tray → Safe mode: restart normally).
* **Animations** for everything: the overlay, pages, the page switcher, dashboard boxes, theme changes, notifications,
  panels and Automation zoom. Settings → Animations turns each one off, sets the speed, or turns them all off
  (performance mode does too).
* **Faster**: switching themes is several times quicker, and so is opening a page for the first time (Settings
  builds only the section you open).
* **Dashboards on several screens**: drag boxes onto another screen, right-click menus open on the screen you
  clicked, and a screen can always show a dashboard of its own (right-click → This screen shows).
* The overlay now opens on the screen with the mouse (Settings → Overlay & Interface can keep it on the primary one).
* **Tidy up, reworked**: columns that keep every box's width, a grid or rows; keeps the order or sorts by name or
  size; only the selected boxes if any are selected; boxes glide into place; Undo or Ctrl+Z puts them back.
* **Settings search**: matches are highlighted and counted per section, and **Only matching settings** hides the rest.
* **Automation**: holding right-click to move around and zooming at the same time no longer jumps or smears; the
  wheel zooms smoothly around the mouse.

## 1.2.0

* **One-click updates**: tray → Update now downloads the new version, swaps it in and restarts. Your notes and
  settings stay where they are. From a git checkout it runs git pull and installs the requirements.
* **Text size**: Settings → Overlay & Interface → Text size (85% to 150%) for every panel, page, menu and pop-up.
* **Bigger node picker**: adding an Automation node now shows bigger names with what each node does underneath.
* **New Automation nodes**: Set wallpaper (a picture, GIF or video, or the next / a random one from a folder),
  Volume (set, up, down, mute), Lock / sleep / shut down, Keep awake, Open a note, Warning on screen,
  Window focused, Internet on / off.
* **Temperatures and GPU**: the CPU / memory / battery trigger also watches CPU temperature, GPU load and GPU
  temperature, so "CPU above 80 °C" can pop up a warning.
* **Warning on screen**: a big warning in the middle of the screen, above everything, that stays until you click
  Got it. "Show a notification" can use it too.
* **Keep awake**: stops the PC sleeping. In the tray, the command palette, a hotkey and the Automation page.
* **Wallpaper command**: Settings → Overlay & Interface lets your own tool change the wallpaper (for themes and
  the Set wallpaper node). Linux plays GIFs with swww and videos with mpvpaper.
* **Open on the last page**: Settings → Overlay & Interface can open the overlay where you left it.
* **Fix**: Calculator, Notes, Timers and other panels come back above the overlay when you click on it or switch
  pages (they could end up behind the Dashboard).
* This "what is new" message after an update (Settings → General can turn it off).
