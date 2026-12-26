//! The icons: lines on a grid of 24 by 24, all drawn by the same hand. They are painted as shapes in buttons and rows,
//! and [`crate::icon_font`] makes a font of them, so that a symbol in a label ("🗑  Delete") is the same icon.
//! They take the colour of the text around them.

use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, vec2};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconShape {
    /// Two sheets, one over the other (copy).
    Copy,
    /// Three by three dots (the keypad).
    Keypad,
    /// A clock face (type a new time).
    Clock,
    /// An eye (preview).
    Eye,
    Dashboard,
    Automation,
    Themes,
    Clipboard,
    /// A cog.
    Settings,
    Notes,
    Timers,
    Calculator,
    /// A calendar page with a tick.
    Today,
    /// Bars of a chart.
    Usage,
    Calendar,
    /// Headphones.
    Hearing,
    /// A pulse line.
    Pulse,
    /// Two music notes.
    Media,
    /// Two sliders.
    Sliders,
    /// A speedometer.
    Gauge,
    Search,
    /// A pencil.
    Edit,
    Close,
    /// Three dots.
    More,
    Battery,
    /// A triangle with an exclamation mark.
    Warning,
    /// A no-entry sign.
    Stop,
    Info,
    /// A tick in a ring.
    Done,
    /// The corners of a QR code.
    Qr,
    /// An arrow that goes round to where it began.
    Undo,
    /// The same the other way.
    Redo,
    /// A waste bin.
    Bin,
    /// A flag (a lap).
    Flag,
    /// A window with a title bar.
    Window,
    /// A tick.
    Check,
    Play,
    Pause,
    /// A square: stop what runs.
    Halt,
    Previous,
    Next,
    Lock,
    Unlock,
    Pin,
    /// An outline.
    Star,
    /// Filled in.
    StarFull,
    /// A circle, one half dark.
    Contrast,
    Alarm,
    Keyboard,
    /// Four squares.
    Grid,
    ChevronDown,
    ChevronUp,
    ChevronRight,
    Sparkle,
    /// A monitor.
    Display,
    Upload,
    Backspace,
    /// A page with lines.
    Pages,
    Layers,
    Bolt,
    Enter,
    Cup,
    File,
    Folder,
    Picture,
    Refresh,
    /// Refresh the other way.
    Restart,
    Target,
    Crosshair,
    /// A disk.
    Save,
    /// A line that goes up.
    Trend,
    Letters,
    Code,
    Film,
    Dice,
    /// A processor.
    Chip,
    Gamepad,
    Broom,
    Ruler,
    Lifebuoy,
    Power,
    Highlighter,
    Line,
    /// A one in a ring.
    Step,
    Scissors,
    Waves,
    /// A see-through square.
    Glass,
    Bell,
    Moon,
    Sun,
    Book,
    Box,
    /// A tick in a box.
    Ticked,
    List,
    Mouse,
    Globe,
    Shuffle,
    Repeat,
    Link,
    Camera,
    /// A drop (blur).
    Drop,
}

impl IconShape {
    /// The line icons, on a grid of 24 by 24. `M`, `L`, `H`, `V`, `C` and `Z` are SVG's; `O x y r` is a circle, `D`
    /// a filled one, `R x y w h r` a rounded rectangle and `A x y r from to` an arc in degrees. `F` fills the outline
    /// after it.
    pub(crate) fn lines(self) -> &'static str {
        match self {
            IconShape::Copy => {
                "R 8.5 8.5 12 12 2.5 M 5.5 15.5 H 5 C 4 15.5 3.5 15 3.5 14 V 5 C 3.5 4 4 3.5 5 3.5 H 14 C 15 3.5 15.5 4 15.5 5 V 5.5"
            }
            IconShape::Keypad => {
                "D 5.5 5.5 1.5 D 12 5.5 1.5 D 18.5 5.5 1.5 D 5.5 12 1.5 D 12 12 1.5 D 18.5 12 1.5 \
                 D 5.5 18.5 1.5 D 12 18.5 1.5 D 18.5 18.5 1.5"
            }
            IconShape::Clock => "O 12 12 8.7 M 12 7 V 12 L 15.5 14",
            IconShape::Eye => "M 2.5 12 C 6 5.8 18 5.8 21.5 12 C 18 18.2 6 18.2 2.5 12 Z O 12 12 2.8",
            IconShape::Dashboard => "R 3 3 7.5 9 2 R 13.5 3 7.5 5.5 2 R 13.5 12 7.5 9 2 R 3 15.5 7.5 5.5 2",
            IconShape::Automation => {
                "O 5.5 6 2.5 O 5.5 18 2.5 O 18.5 12 2.5 M 8 6 C 13 6 11 12 16 12 M 8 18 C 13 18 11 12 16 12"
            }
            IconShape::Themes => {
                "M 12 3 C 7 3 3 7 3 12 C 3 17 7 21 12 21 C 13.6 21 14.2 20 14 18.8 C 13.6 17 12.8 16.8 13 15.8 \
                 C 13.2 14.8 14 14.5 15 14.5 L 17 14.5 C 19.6 14.5 21 13 21 11 C 21 6.5 17 3 12 3 Z \
                 D 7.5 12 1.2 D 10 7.6 1.2 D 15 7.6 1.2"
            }
            IconShape::Clipboard => "R 5 4.5 14 16.5 2.5 R 9 2.5 6 4 1.2 M 9 11.5 H 15 M 9 15.5 H 13",
            IconShape::Settings => {
                "O 12 12 3 O 12 12 6.6 M 18.6 12 H 21 M 5.4 12 H 3 M 12 18.6 V 21 M 12 5.4 V 3 \
                 M 16.7 16.7 L 18.4 18.4 M 7.3 7.3 L 5.6 5.6 M 16.7 7.3 L 18.4 5.6 M 7.3 16.7 L 5.6 18.4"
            }
            IconShape::Notes => {
                "M 14 3 H 7 C 5.4 3 4.5 3.9 4.5 5.5 V 18.5 C 4.5 20.1 5.4 21 7 21 H 17 C 18.6 21 19.5 20.1 19.5 18.5 \
                 V 8.5 Z M 8.5 12 H 15.5 M 8.5 16 H 13"
            }
            IconShape::Timers => {
                "O 12 13.5 7.5 M 12 13.5 V 9.3 M 9.5 2.8 H 14.5 M 12 2.8 V 6 M 17.6 7.6 L 19.4 5.8"
            }
            IconShape::Calculator => {
                "R 5 3 14 18 2.5 M 8.5 7.5 H 15.5 D 8.8 12 1 D 12 12 1 D 15.2 12 1 D 8.8 16.5 1 D 12 16.5 1 D 15.2 16.5 1"
            }
            IconShape::Today => {
                "R 3.5 4.5 17 16 2.5 M 8 2.8 V 6.3 M 16 2.8 V 6.3 M 8.2 13.2 L 11 16 L 16 10.6"
            }
            IconShape::Usage => "M 4 20 H 20 M 7 20 V 13 M 12 20 V 5 M 17 20 V 9.5",
            IconShape::Calendar => {
                "R 3.5 4.5 17 16 2.5 M 3.5 9.5 H 20.5 M 8 2.8 V 6.3 M 16 2.8 V 6.3 D 8 14.5 1 D 12 14.5 1 D 16 14.5 1"
            }
            IconShape::Hearing => {
                "M 4 15 V 12 C 4 7.5 7.5 4 12 4 C 16.5 4 20 7.5 20 12 V 15 R 3 14 4.5 6.5 1.8 R 16.5 14 4.5 6.5 1.8"
            }
            IconShape::Pulse => "M 3 12 H 7 L 10 5 L 14 19 L 17 12 H 21",
            IconShape::Media => "O 7 17.5 2.8 O 17 15.5 2.8 M 9.8 17.5 V 6 L 19.8 4 V 15.5",
            IconShape::Sliders => {
                "M 4 7.5 H 13 O 15.2 7.5 2.2 M 17.4 7.5 H 20 M 4 16.5 H 6.6 O 8.8 16.5 2.2 M 11 16.5 H 20"
            }
            IconShape::Gauge => "A 12 14 8.5 170 370 M 12 14 L 16 9.2 D 12 14 1.4",
            IconShape::Search => "O 10.5 10.5 6.5 M 15.3 15.3 L 20.5 20.5",
            IconShape::Edit => {
                "M 4 20 L 5 15.5 L 16 4.5 C 17 3.5 18.5 3.5 19.5 4.5 C 20.5 5.5 20.5 7 19.5 8 L 8.5 19 Z \
                 M 14 6.5 L 17.5 10"
            }
            IconShape::Close => "M 6 6 L 18 18 M 18 6 L 6 18",
            IconShape::More => "D 5.5 12 1.5 D 12 12 1.5 D 18.5 12 1.5",
            IconShape::Battery => "R 2.5 7.5 16 9 2.2 M 21.5 10.5 V 13.5",
            IconShape::Warning => {
                "M 10.6 4.6 L 2.9 17.8 C 2.3 18.9 3 20.2 4.3 20.2 H 19.7 C 21 20.2 21.7 18.9 21.1 17.8 L 13.4 4.6 \
                 C 12.8 3.5 11.2 3.5 10.6 4.6 Z M 12 9.5 V 13.8 D 12 16.8 1.1"
            }
            IconShape::Stop => "O 12 12 9 M 7.5 12 H 16.5",
            IconShape::Info => "O 12 12 9 M 12 11.2 V 16.4 D 12 7.9 1.1",
            IconShape::Qr => {
                "R 3.5 3.5 7 7 1.2 R 13.5 3.5 7 7 1.2 R 3.5 13.5 7 7 1.2 M 14 14 H 17 V 17.2 M 20.5 14 V 17.2 \
                 M 14 20.5 H 17.2 M 20.5 20.5 H 20.4"
            }
            IconShape::Undo => "A 12.5 12.5 7 -150 140 M 5.6 4.4 V 9.2 H 10.4",
            IconShape::Redo => "A 11.5 12.5 7 -320 -30 M 18.4 4.4 V 9.2 H 13.6",
            IconShape::Bin => {
                "M 4 6.5 H 20 M 9 6.5 V 4 H 15 V 6.5 M 6 6.5 L 7 20 H 17 L 18 6.5 M 10 10.5 V 16 M 14 10.5 V 16"
            }
            IconShape::Flag => "M 6 21 V 4 H 18.5 L 15.5 8.5 L 18.5 13 H 6",
            IconShape::Window => "R 3 4.5 18 15 2.5 M 3 9.2 H 21",
            IconShape::Done => "O 12 12 9 M 8 12.3 L 11 15.2 L 16.2 9.4",
            IconShape::Check => "M 5 12.8 L 10 17.6 L 19.2 7",
            IconShape::Play => "M 8 5 L 19 12 L 8 19 Z",
            IconShape::Pause => "M 9 5.5 V 18.5 M 15 5.5 V 18.5",
            IconShape::Halt => "R 6 6 12 12 2",
            IconShape::Previous => "M 17.5 6 L 9 12 L 17.5 18 Z M 6.5 6 V 18",
            IconShape::Next => "M 6.5 6 L 15 12 L 6.5 18 Z M 17.5 6 V 18",
            IconShape::Lock => {
                "R 5 10.5 14 10 2.5 M 8 10.5 V 8 C 8 5.5 9.7 3.8 \
                 12 3.8 C 14.3 3.8 16 5.5 16 8 V 10.5 M 12 14.3 V 16.7"
            }
            IconShape::Unlock => {
                "R 5 10.5 14 10 2.5 M 8 10.5 V 7.5 C 8 5.2 9.7 \
                 3.6 12 3.6 C 13.8 3.6 15.2 4.6 15.8 6.2 M 12 14.3 V 16.7"
            }
            IconShape::Pin => "M 9 3.5 H 15 L 14.4 9.5 L 17.5 13.5 H 6.5 L 9.6 9.5 Z M 12 13.5 V 20.5",
            IconShape::Star => {
                "M 12 3.6 L 14.6 9 L 20.5 9.8 L 16.2 13.9 L 17.3 19.8 \
                 L 12 17 L 6.7 19.8 L 7.8 13.9 L 3.5 9.8 L 9.4 9 Z"
            }
            IconShape::StarFull => {
                "F M 12 3.6 L 14.6 9 L 20.5 9.8 L 16.2 13.9 L 17.3 19.8 \
                 L 12 17 L 6.7 19.8 L 7.8 13.9 L 3.5 9.8 L 9.4 9 Z"
            }
            IconShape::Contrast => "O 12 12 8.5 F M 12 3.5 A 12 12 8.5 -90 90 Z",
            IconShape::Alarm => "O 12 13 7.2 M 12 9 V 13 L 14.8 14.8 M 5 4 L 2.8 6.2 M 19 4 L 21.2 6.2",
            IconShape::Keyboard => {
                "R 2.5 6 19 12 2.5 D 6.5 10 0.9 D 10.2 10 \
                 0.9 D 13.8 10 0.9 D 17.5 10 0.9 M 8 14.3 H 16"
            }
            IconShape::Grid => {
                "R 4 4 6.8 6.8 1.6 R 13.2 4 6.8 6.8 1.6 R 4 13.2 6.8 6.8 1.6 R 13.2 13.2 6.8 6.8 1.6"
            }
            IconShape::ChevronDown => "M 6.5 9.5 L 12 15 L 17.5 9.5",
            IconShape::ChevronUp => "M 6.5 14.5 L 12 9 L 17.5 14.5",
            IconShape::ChevronRight => "M 9.5 6.5 L 15 12 L 9.5 17.5",
            IconShape::Sparkle => {
                "M 12 3 C 12.8 8.6 15.4 11.2 21 12 C 15.4 12.8 12.8 15.4 12 \
                 21 C 11.2 15.4 8.6 12.8 3 12 C 8.6 11.2 11.2 8.6 12 3 Z"
            }
            IconShape::Display => "R 3 4.5 18 12 2 M 12 16.5 V 20 M 8 20 H 16",
            IconShape::Upload => "M 12 16 V 4.5 M 7 9.5 L 12 4.5 L 17 9.5 M 4.5 15.5 V 19.5 H 19.5 V 15.5",
            IconShape::Backspace => {
                "M 8 5.5 H 19 C 20.3 5.5 21 6.2 21 7.5 V 16.5 C 21 17.8 20.3 18.5 \
                 19 18.5 H 8 L 2.5 12 Z M 11 9.5 L 16 14.5 M 16 9.5 L 11 14.5"
            }
            IconShape::Pages => "R 4 3.5 16 17 2 M 8 8.3 H 16 M 8 12 H 16 M 8 15.7 H 13",
            IconShape::Layers => "M 12 3.5 L 21 8.5 L 12 13.5 L 3 8.5 Z M 3 13 L 12 18 L 21 13",
            IconShape::Bolt => "M 13 3 L 5 13.5 H 11 L 10 21 L 19 10 H 12.6 Z",
            IconShape::Enter => "M 19 5.5 V 12.5 H 5.5 M 10 8 L 5.5 12.5 L 10 17",
            IconShape::Cup => {
                "M 5 8 H 16 V 14.5 C 16 17 14.5 18.5 12 18.5 H 9 C 6.5 18.5 5 17 5 14.5 Z M 16 \
                 9.8 H 17.6 C 19.3 9.8 20.3 10.8 20.3 12.3 C 20.3 13.8 19.3 14.8 17.6 14.8 H 16 M 8.5 3 V 5 M 12.5 \
                 3 V 5"
            }
            IconShape::File => {
                "M 14 3 H 7 C 5.4 3 4.5 3.9 4.5 5.5 V 18.5 C 4.5 20.1 5.4 21 7 \
                 21 H 17 C 18.6 21 19.5 20.1 19.5 18.5 V 8.5 Z M 14 3 V 8.5 H 19.5"
            }
            IconShape::Folder => {
                "M 3 7 C 3 5.6 3.8 4.8 5.2 4.8 H 9 L 11.2 7.3 H 18.8 C 20.2 7.3 21 \
                 8.1 21 9.5 V 17 C 21 18.4 20.2 19.2 18.8 19.2 H 5.2 C 3.8 19.2 3 18.4 3 17 Z"
            }
            IconShape::Picture => {
                "R 3 4.5 18 15 2.5 O 8.5 9.8 1.7 M 3.5 17.5 L 9 13 L 12.5 16 L 16 12.5 L 20.5 16.8"
            }
            IconShape::Refresh => "A 12 12 7.6 -320 -60 M 16.4 2.6 V 6.4 H 12.4",
            IconShape::Restart => "A 12 12 7.6 -120 140 M 7.6 2.6 V 6.4 H 11.6",
            IconShape::Target => "O 12 12 8.5 O 12 12 3.5",
            IconShape::Crosshair => "O 12 12 6.5 M 12 2.5 V 8 M 12 16 V 21.5 M 2.5 12 H 8 M 16 12 H 21.5",
            IconShape::Save => {
                "M 5.5 4 H 16 L 20 8 V 18.5 C 20 19.5 19.5 20 18.5 20 H 5.5 C 4.5 20 4 19.5 4 18.5 V \
                 5.5 C 4 4.5 4.5 4 5.5 4 Z M 8 4 V 8.5 H 14.5 V 4 M 7.5 20 V 13.5 H 16.5 V 20"
            }
            IconShape::Trend => "M 3.5 17 L 9.5 11 L 13.5 15 L 20.5 7.5 M 15.5 7.5 H 20.5 V 12.5",
            IconShape::Letters => {
                "M 3.5 18.5 L 8.5 5.5 L 13.5 18.5 M 5.2 14 H 11.8 O 18 15 2.9 M 20.9 12 V 18.5"
            }
            IconShape::Code => "M 8.5 7 L 3.5 12 L 8.5 17 M 15.5 7 L 20.5 12 L 15.5 17",
            IconShape::Film => {
                "R 3 4.5 18 15 2 M 7.5 4.5 V 19.5 M 16.5 4.5 V 19.5 M 3 \
                 9.5 H 7.5 M 3 14.5 H 7.5 M 16.5 9.5 H 21 M 16.5 14.5 H 21"
            }
            IconShape::Dice => "R 4 4 16 16 3 D 8.7 8.7 1.2 D 15.3 8.7 1.2 D 8.7 15.3 1.2 D 15.3 15.3 1.2",
            IconShape::Chip => {
                "R 6 6 12 12 2 R 9.7 9.7 4.6 4.6 0.8 M 9.5 3 V 6 M 14.5 3 V 6 M 9.5 18 V \
                 21 M 14.5 18 V 21 M 3 9.5 H 6 M 3 14.5 H 6 M 18 9.5 H 21 M 18 14.5 H 21"
            }
            IconShape::Gamepad => {
                "M 7.5 7 H 16.5 C 19.5 7 21 9.5 21.5 14.5 C 21.8 17.5 19 18.8 17.3 16.5 L 16 14.8 H 8 L 6.7 \
                 16.5 C 5 18.8 2.2 17.5 2.5 14.5 C 3 9.5 4.5 7 7.5 7 Z M 8.5 9.3 V 12.3 M 7 10.8 H 10 \
                 D 15 10 0.9 D 17 11.8 0.9"
            }
            IconShape::Broom => {
                "M 19.5 3.5 L 13 10 M 9.5 9 L 15 14.5 C 13.5 18.5 10.5 20.5 5 20.5 L 3.5 \
                 19 C 3.8 13.5 5.7 10.5 9.5 9 Z M 7.5 20 L 10 16 M 4.5 16.8 L 7.5 14"
            }
            IconShape::Ruler => {
                "M 15.5 3.5 L 20.5 8.5 L 8.5 20.5 L 3.5 15.5 Z M 12.8 \
                 6.2 L 14.8 8.2 M 9.8 9.2 L 12.3 11.7 M 6.8 12.2 L 8.8 14.2"
            }
            IconShape::Lifebuoy => {
                "O 12 12 8.7 O 12 12 3.6 M 5.9 5.9 L 9.4 9.4 M 18.1 \
                 5.9 L 14.6 9.4 M 5.9 18.1 L 9.4 14.6 M 18.1 18.1 L 14.6 14.6"
            }
            IconShape::Power => "A 12 13 7.6 -55 235 M 12 3.5 V 11.5",
            IconShape::Highlighter => "M 4 20.5 H 12 M 7 16.8 L 6 13.5 L 14.5 4.5 L 19 9 L 10 17.2 Z",
            IconShape::Line => "M 4.5 19.5 L 19.5 4.5",
            IconShape::Step => "O 12 12 8.7 M 10.2 9.6 L 12.4 8 V 16",
            IconShape::Scissors => "O 6.5 6.5 2.6 O 6.5 17.5 2.6 M 8.8 7.9 L 20 16.5 M 8.8 16.1 L 20 7.5",
            IconShape::Waves => {
                "M 3 8 C 6 5.5 9 5.5 12 8 C 15 10.5 18 10.5 21 8 \
                 M 3 15 C 6 12.5 9 12.5 12 15 C 15 17.5 18 17.5 21 15"
            }
            IconShape::Glass => "R 4 4 16 16 4 M 8 12 L 12 8 M 11 15.5 L 15.5 11",
            IconShape::Bell => {
                "M 6 10 C 6 6.3 8.4 4 12 4 C 15.6 4 18 6.3 18 10 V 13.5 \
                 L 19.8 16.8 H 4.2 L 6 13.5 Z M 10 19.6 C 10.8 20.8 13.2 20.8 14 19.6"
            }
            IconShape::Moon => {
                "M 19.5 14.5 C 14 17 8 12 9.8 4.5 C 6 5.8 3.5 9 3.8 \
                 13 C 4.2 17.5 8 20.7 12.5 20.2 C 15.8 19.8 18.3 17.7 19.5 14.5 Z"
            }
            IconShape::Sun => {
                "O 12 12 4 M 12 2.5 V 4.8 M 12 19.2 V 21.5 M 2.5 12 H 4.8 M 19.2 12 H 21.5 \
                 M 5.3 5.3 L 6.9 6.9 M 17.1 17.1 L 18.7 18.7 M 18.7 5.3 L 17.1 6.9 M 6.9 17.1 L 5.3 18.7"
            }
            IconShape::Book => {
                "M 5 5.5 C 5 4 6 3.2 7.5 3.2 H 19 V 17 H 7.5 C 6 17 5 17.8 5 \
                 19 C 5 20.2 6 20.8 7.5 20.8 H 19 V 17 M 5 19 V 5.5 M 9 7.5 H 15"
            }
            IconShape::Box => {
                "M 12 3 L 20.5 7.5 V 16.5 L 12 21 L 3.5 16.5 V \
                 7.5 Z M 3.5 7.5 L 12 12 L 20.5 7.5 M 12 12 V 21"
            }
            IconShape::Ticked => "R 4 4 16 16 3 M 8 12.3 L 11 15.2 L 16.2 9.2",
            IconShape::List => {
                "M 9 6.5 H 20 M 9 12 H 20 M 9 17.5 H 20 D 4.8 6.5 1.1 D 4.8 12 1.1 D 4.8 17.5 1.1"
            }
            IconShape::Mouse => "R 6.5 3 11 18 5.5 M 12 6.5 V 10",
            IconShape::Globe => {
                "O 12 12 8.7 M 3.3 12 H 20.7 M 12 3.3 C 8 \
                 7.5 8 16.5 12 20.7 M 12 3.3 C 16 7.5 16 16.5 12 20.7"
            }
            IconShape::Shuffle => {
                "M 3.5 7 H 6.5 C 11 7 12 17 17 17 H 20.5 M 3.5 17 H 6.5 C 8.6 17 9.8 14.9 10.9 12.7 \
                 M 13 9.6 C 14 8 15.2 7 17 7 H 20.5 M 17.7 4.2 L 20.5 7 L 17.7 9.8 M 17.7 14.2 L 20.5 17 L 17.7 19.8"
            }
            IconShape::Repeat => {
                "M 4 11 V 10 C 4 7.8 5.3 6.5 7.5 6.5 H 19.5 M 16.7 3.7 L 19.5 6.5 L 16.7 9.3 \
                 M 20 13 V 14 C 20 16.2 18.7 17.5 16.5 17.5 H 4.5 M 7.3 14.7 L 4.5 17.5 L 7.3 20.3"
            }
            IconShape::Link => {
                "M 10 14 C 11.6 15.6 13.8 15.6 15.4 14 L 18.9 10.5 C 20.5 8.9 20.5 6.6 18.9 5.1 \
                 C 17.4 3.5 15.1 3.5 13.5 5.1 L 12 6.6 M 14 10 C 12.4 8.4 10.2 8.4 8.6 10 L 5.1 13.5 \
                 C 3.5 15.1 3.5 17.4 5.1 18.9 C 6.6 20.5 8.9 20.5 10.5 18.9 L 12 17.4"
            }
            IconShape::Camera => {
                "M 8.2 6.5 L 9.6 4.2 H 14.4 L 15.8 6.5 H 18.5 C 20 6.5 21 7.5 21 9 V 17 C 21 18.5 20 19.5 18.5 19.5 \
                 H 5.5 C 4 19.5 3 18.5 3 17 V 9 C 3 7.5 4 6.5 5.5 6.5 Z O 12 13 3.6"
            }
            IconShape::Drop => {
                "M 12 3 C 15.5 7.2 18.5 10.4 18.5 14.3 C 18.5 18 15.7 20.8 12 20.8 C 8.3 20.8 5.5 18 5.5 14.3 \
                 C 5.5 10.4 8.5 7.2 12 3 Z M 9 15 C 9.3 16.5 10.4 17.4 11.8 17.6"
            }
        }
    }

    /// The icon of one of the overlay's pages.
    pub fn of_page(key: &str) -> IconShape {
        match key {
            "dashboard" => IconShape::Dashboard,
            "automation" => IconShape::Automation,
            "themes" => IconShape::Themes,
            "clipboard" => IconShape::Clipboard,
            "notes" => IconShape::Notes,
            "timers" => IconShape::Timers,
            "reminders" => IconShape::Alarm,
            "calculator" => IconShape::Calculator,
            "today" => IconShape::Today,
            "stats" => IconShape::Usage,
            "calendar" => IconShape::Calendar,
            "hearing" => IconShape::Hearing,
            "sysmon" => IconShape::Pulse,
            "media" => IconShape::Media,
            "syscontrol" => IconShape::Sliders,
            "performance" => IconShape::Gauge,
            "screenshots" => IconShape::Camera,
            "notifications" => IconShape::Bell,
            "wallpapers" => IconShape::Picture,
            _ => IconShape::Settings,
        }
    }

    /// The icon of a section of Settings.
    pub fn of_section(key: &str) -> IconShape {
        match key {
            "general" => IconShape::Settings,
            "ui" => IconShape::Layers,
            "animations" => IconShape::Sparkle,
            "appearance" => IconShape::Themes,
            "nav" => IconShape::Window,
            "snippets" => IconShape::Clipboard,
            "doodle" => IconShape::Edit,
            "timer" => IconShape::Timers,
            "colorpicker" => IconShape::Crosshair,
            "textgrab" => IconShape::Letters,
            "promptlog" => IconShape::Code,
            "keybinds" => IconShape::Keyboard,
            "vault" => IconShape::Lock,
            "metadata" => IconShape::Broom,
            "reminders" => IconShape::Alarm,
            "snapper" => IconShape::Grid,
            "ruler" => IconShape::Ruler,
            "qr" => IconShape::Qr,
            "screenshot" => IconShape::Camera,
            "atlas_sync" => IconShape::Globe,
            "caelestia" => IconShape::Glass,
            other => IconShape::of_page(other),
        }
    }

    /// The icon that stands for a symbol in a label ("🗑  Delete"), so that they are all drawn by the same hand.
    pub fn of_symbol(symbol: &str) -> Option<IconShape> {
        let mut chars = symbol.chars().filter(|c| *c != '\u{fe0f}');
        let c = chars.next()?;
        // more than one character is a word
        chars
            .next()
            .is_none()
            .then(|| SYMBOLS.iter().find(|(_, s)| s.contains(c)).map(|(shape, _)| *shape))?
    }

    /// Where the icon is in the icon font: every one has a place of its own there, whether a symbol leads to it or not.
    pub fn code(self) -> char {
        char::from_u32(0xF_0000 + self as u32).expect("in a private plane")
    }

    /// Draws the icon so that its whole grid fills `rect`.
    pub fn paint_line(self, painter: &Painter, rect: Rect, colour: Color32) {
        let look = IconLook::of(painter.ctx());
        let side = rect.width().min(rect.height());
        if look.style == IconStyle::Filled {
            // an outline that goes in and out can not be filled as a shape; the font has it
            let font = egui::FontId::new(side / crate::icon_font::SIZE, egui::FontFamily::Proportional);
            painter.text(rect.center(), egui::Align2::CENTER_CENTER, self.code(), font, colour);
            return;
        }
        let unit = side / 24.0;
        let from = rect.center() - vec2(12.0, 12.0) * unit;
        let place = |p: [f32; 2]| from + vec2(p[0], p[1]) * unit;
        let stroke = Stroke::new((unit * look.weight).max(1.1), colour);
        for part in parts(self.lines()) {
            match part {
                Part::Dot { at, r } => {
                    painter.circle_filled(place(at), r * unit, colour);
                }
                Part::Line { points, closed, filled } => {
                    let points: Vec<Pos2> = points.into_iter().map(place).collect();
                    if filled {
                        // from its middle: a star has no other way to be filled with triangles
                        let middle = points.iter().fold(vec2(0.0, 0.0), |sum, p| sum + p.to_vec2())
                            / points.len() as f32;
                        let mut mesh = egui::Mesh::default();
                        mesh.colored_vertex(middle.to_pos2(), colour);
                        for p in &points {
                            mesh.colored_vertex(*p, colour);
                        }
                        let n = points.len() as u32;
                        for k in 0..n {
                            mesh.add_triangle(0, 1 + k, 1 + (k + 1) % n);
                        }
                        painter.add(Shape::mesh(mesh));
                    }
                    if !closed {
                        // round ends, as a pen would leave them
                        for end in [points[0], points[points.len() - 1]] {
                            painter.circle_filled(end, stroke.width / 2.0, colour);
                        }
                    }
                    painter.add(if closed {
                        Shape::closed_line(points, stroke)
                    } else {
                        Shape::line(points, stroke)
                    });
                }
            }
        }
    }

    /// Draws the icon inside `rect`, about 70 % of its size.
    pub fn paint(self, painter: &Painter, rect: Rect, colour: Color32) {
        let side = rect.width().min(rect.height()) * 0.69;
        self.paint_line(painter, Rect::from_center_size(rect.center(), vec2(side, side)), colour);
    }
}

/// How the icons are drawn (Settings, Appearance).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum IconStyle {
    #[default]
    Line,
    Filled,
    /// None in front of words. Buttons that are only an icon keep it, and so do signs like ✓ and ⚠.
    None,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IconLook {
    pub style: IconStyle,
    /// How thick the lines are, on the grid of 24.
    pub weight: f32,
}

impl Default for IconLook {
    fn default() -> IconLook {
        IconLook { style: IconStyle::Line, weight: 1.7 }
    }
}

impl IconLook {
    pub fn new(style: &str, weight: f64) -> IconLook {
        let style = match style {
            "filled" => IconStyle::Filled,
            "none" => IconStyle::None,
            _ => IconStyle::Line,
        };
        IconLook { style, weight: weight.clamp(1.2, 2.2) as f32 }
    }

    fn id() -> egui::Id {
        egui::Id::unique("lum-icon-look")
    }

    pub fn of(ctx: &egui::Context) -> IconLook {
        ctx.data(|d| d.get_temp(IconLook::id())).unwrap_or_default()
    }

    pub(crate) fn install(self, ctx: &egui::Context) {
        ctx.data_mut(|d| d.insert_temp(IconLook::id(), self));
    }
}

/// Every icon.
pub const ALL: [IconShape; 101] = [
    IconShape::Copy,
    IconShape::Keypad,
    IconShape::Clock,
    IconShape::Eye,
    IconShape::Dashboard,
    IconShape::Automation,
    IconShape::Themes,
    IconShape::Clipboard,
    IconShape::Settings,
    IconShape::Notes,
    IconShape::Timers,
    IconShape::Calculator,
    IconShape::Today,
    IconShape::Usage,
    IconShape::Calendar,
    IconShape::Hearing,
    IconShape::Pulse,
    IconShape::Media,
    IconShape::Sliders,
    IconShape::Gauge,
    IconShape::Search,
    IconShape::Edit,
    IconShape::Close,
    IconShape::More,
    IconShape::Battery,
    IconShape::Warning,
    IconShape::Stop,
    IconShape::Info,
    IconShape::Done,
    IconShape::Qr,
    IconShape::Undo,
    IconShape::Redo,
    IconShape::Bin,
    IconShape::Flag,
    IconShape::Window,
    IconShape::Check,
    IconShape::Play,
    IconShape::Pause,
    IconShape::Halt,
    IconShape::Previous,
    IconShape::Next,
    IconShape::Lock,
    IconShape::Unlock,
    IconShape::Pin,
    IconShape::Star,
    IconShape::StarFull,
    IconShape::Contrast,
    IconShape::Alarm,
    IconShape::Keyboard,
    IconShape::Grid,
    IconShape::ChevronDown,
    IconShape::ChevronUp,
    IconShape::ChevronRight,
    IconShape::Sparkle,
    IconShape::Display,
    IconShape::Upload,
    IconShape::Backspace,
    IconShape::Pages,
    IconShape::Layers,
    IconShape::Bolt,
    IconShape::Enter,
    IconShape::Cup,
    IconShape::File,
    IconShape::Folder,
    IconShape::Picture,
    IconShape::Refresh,
    IconShape::Restart,
    IconShape::Target,
    IconShape::Crosshair,
    IconShape::Save,
    IconShape::Trend,
    IconShape::Letters,
    IconShape::Code,
    IconShape::Film,
    IconShape::Dice,
    IconShape::Chip,
    IconShape::Gamepad,
    IconShape::Broom,
    IconShape::Ruler,
    IconShape::Lifebuoy,
    IconShape::Power,
    IconShape::Highlighter,
    IconShape::Line,
    IconShape::Step,
    IconShape::Scissors,
    IconShape::Waves,
    IconShape::Glass,
    IconShape::Bell,
    IconShape::Moon,
    IconShape::Sun,
    IconShape::Book,
    IconShape::Box,
    IconShape::Ticked,
    IconShape::List,
    IconShape::Mouse,
    IconShape::Globe,
    IconShape::Shuffle,
    IconShape::Repeat,
    IconShape::Link,
    IconShape::Camera,
    IconShape::Drop,
];

/// The symbols that stand in labels, and the icon each is drawn as.
pub const SYMBOLS: [(IconShape, &str); 84] = [
    (IconShape::Camera, "📷"),
    (IconShape::Copy, "⧉⎘"),
    (IconShape::Themes, "🎨"),
    (IconShape::Window, "🗔"),
    (IconShape::Clock, "◷"),
    (IconShape::Eye, "👁"),
    (IconShape::Clipboard, "📋"),
    (IconShape::Settings, "⚙"),
    (IconShape::Notes, "📝"),
    (IconShape::Timers, "⏱⏲"),
    (IconShape::Calculator, "🧮"),
    (IconShape::Calendar, "📅"),
    (IconShape::Hearing, "🎧"),
    (IconShape::Media, "♪♫🎵"),
    (IconShape::Usage, "📊"),
    (IconShape::Search, "🔍⌕"),
    (IconShape::Edit, "✎✏"),
    (IconShape::Close, "✕"),
    (IconShape::More, "⋯"),
    (IconShape::Warning, "⚠"),
    (IconShape::Undo, "↶"),
    (IconShape::Redo, "↷"),
    (IconShape::Bin, "🗑"),
    (IconShape::Check, "✓✔"),
    (IconShape::Play, "▶"),
    (IconShape::Pause, "⏸"),
    (IconShape::Halt, "■"),
    (IconShape::Previous, "⏮◀"),
    (IconShape::Next, "⏭"),
    (IconShape::Lock, "🔒🔐"),
    (IconShape::Unlock, "🔓"),
    (IconShape::Pin, "📌"),
    (IconShape::Star, "☆"),
    (IconShape::StarFull, "★"),
    (IconShape::Contrast, "◐◑"),
    (IconShape::Alarm, "⏰"),
    (IconShape::Keyboard, "⌨"),
    (IconShape::Grid, "▦"),
    (IconShape::ChevronDown, "▾▼"),
    (IconShape::ChevronUp, "▴▲"),
    (IconShape::ChevronRight, "▸"),
    (IconShape::Sparkle, "✦✧✨"),
    (IconShape::Display, "▭🖥"),
    (IconShape::Upload, "⬆📤"),
    (IconShape::Backspace, "⌫"),
    (IconShape::Pages, "▤"),
    (IconShape::Layers, "▣"),
    (IconShape::Bolt, "⚡"),
    (IconShape::Enter, "⏎"),
    (IconShape::Cup, "☕"),
    (IconShape::File, "📄"),
    (IconShape::Folder, "📁🗀"),
    (IconShape::Picture, "🖼"),
    (IconShape::Refresh, "↻⟳🔄"),
    (IconShape::Restart, "↺"),
    (IconShape::Target, "◉◎🎯"),
    (IconShape::Crosshair, "⌖"),
    (IconShape::Save, "💾"),
    (IconShape::Trend, "📈"),
    (IconShape::Letters, "🔤"),
    (IconShape::Code, "🐍"),
    (IconShape::Film, "🎬"),
    (IconShape::Dice, "⚄"),
    (IconShape::Chip, "◆"),
    (IconShape::Gamepad, "🎮"),
    (IconShape::Broom, "🧹"),
    (IconShape::Ruler, "📏"),
    (IconShape::Lifebuoy, "🛟"),
    (IconShape::Power, "⏻"),
    (IconShape::Highlighter, "▌"),
    (IconShape::Line, "╱"),
    (IconShape::Step, "①"),
    (IconShape::Scissors, "✂"),
    (IconShape::Waves, "≋≈"),
    (IconShape::Glass, "▢"),
    (IconShape::Bell, "🔔◔"),
    (IconShape::Moon, "☾🌙"),
    (IconShape::Sun, "☀"),
    (IconShape::Book, "📕"),
    (IconShape::Box, "📦"),
    (IconShape::Ticked, "☑"),
    (IconShape::List, "☰"),
    (IconShape::Mouse, "🖱"),
    (IconShape::Globe, "🌐"),
];

/// What an icon is made of, on the grid of 24.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Part {
    Line { points: Vec<[f32; 2]>, closed: bool, filled: bool },
    Dot { at: [f32; 2], r: f32 },
}

/// Reads the line data of an icon.
pub(crate) fn parts(data: &str) -> Vec<Part> {
    let mut words = data.split_ascii_whitespace();
    let mut out = Vec::new();
    let mut path: Vec<[f32; 2]> = Vec::new();
    let mut filled = false;
    fn finish(out: &mut Vec<Part>, path: &mut Vec<[f32; 2]>, closed: bool, filled: &mut bool) {
        let points = std::mem::take(path);
        if points.len() > 1 {
            out.push(Part::Line { points, closed, filled: std::mem::take(filled) });
        }
    }
    let round = |x: f32, y: f32, r: f32, a: f32, b: f32, steps: usize| {
        (0..=steps).map(move |i| {
            let t = (a + (b - a) * i as f32 / steps as f32).to_radians();
            [x + r * t.cos(), y + r * t.sin()]
        })
    };
    while let Some(command) = words.next() {
        let mut n = || words.next().and_then(|w| w.parse::<f32>().ok()).unwrap_or(0.0);
        let at = path.last().copied().unwrap_or_default();
        match command {
            "F" => {
                finish(&mut out, &mut path, false, &mut filled);
                filled = true;
            }
            "M" => {
                let fill = std::mem::take(&mut filled);
                finish(&mut out, &mut path, false, &mut false);
                filled = fill;
                path.push([n(), n()]);
            }
            "L" => path.push([n(), n()]),
            "H" => path.push([n(), at[1]]),
            "V" => path.push([at[0], n()]),
            "C" => {
                let p = [at, [n(), n()], [n(), n()], [n(), n()]];
                for i in 1..=8 {
                    let t = i as f32 / 8.0;
                    let u = 1.0 - t;
                    let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
                    let on = |k: usize| a * p[0][k] + b * p[1][k] + c * p[2][k] + d * p[3][k];
                    path.push([on(0), on(1)]);
                }
            }
            "Z" => finish(&mut out, &mut path, true, &mut filled),
            "O" => {
                finish(&mut out, &mut path, false, &mut filled);
                path = round(n(), n(), n(), 0.0, 360.0, 32).take(32).collect();
                finish(&mut out, &mut path, true, &mut filled);
            }
            "D" => {
                finish(&mut out, &mut path, false, &mut filled);
                out.push(Part::Dot { at: [n(), n()], r: n() });
            }
            "R" => {
                finish(&mut out, &mut path, false, &mut filled);
                let (x, y, w, h, r) = (n(), n(), n(), n(), n());
                for (cx, cy, from) in [
                    (x + w - r, y + r, -90.0),
                    (x + w - r, y + h - r, 0.0),
                    (x + r, y + h - r, 90.0),
                    (x + r, y + r, 180.0),
                ] {
                    path.extend(round(cx, cy, r, from, from + 90.0, 5));
                }
                finish(&mut out, &mut path, true, &mut filled);
            }
            // goes on with the outline that is being filled, or is a line of its own
            "A" => {
                if !filled {
                    finish(&mut out, &mut path, false, &mut filled);
                }
                path.extend(round(n(), n(), n(), n(), n(), 20));
                if !filled {
                    finish(&mut out, &mut path, false, &mut filled);
                }
            }
            _ => {}
        }
    }
    finish(&mut out, &mut path, false, &mut filled);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_is_drawn_inside_its_grid() {
        for (i, icon) in ALL.iter().enumerate() {
            assert_eq!(*icon as usize, i, "the list is in the order of the icons");
            let parts = parts(icon.lines());
            assert!(!parts.is_empty(), "{icon:?} is empty");
            for part in parts {
                let points = match part {
                    Part::Dot { at, .. } => vec![at],
                    Part::Line { points, .. } => points,
                };
                for p in points {
                    assert!(p.iter().all(|v| (2.0..=22.0).contains(v)), "{icon:?} has {p:?}");
                }
            }
        }
    }

    #[test]
    fn a_symbol_leads_to_one_icon() {
        let all: Vec<char> = SYMBOLS.iter().flat_map(|(_, s)| s.chars()).collect();
        for (i, c) in all.iter().enumerate() {
            assert!(!all[..i].contains(c), "{c} twice");
        }
        assert_eq!(IconShape::of_symbol("🗑"), Some(IconShape::Bin));
        assert_eq!(IconShape::of_symbol("✏\u{fe0f}"), Some(IconShape::Edit));
        assert_eq!(IconShape::of_symbol("A"), None);
        assert_eq!(IconShape::of_symbol("✕✕"), None);
    }
}
