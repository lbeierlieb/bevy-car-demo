//! What a file of the catalogue says, for reading: its figures as written, each with the
//! comment beside it (which mostly says its unit) or the unit its kind's figures are in
//! (`unit`). Only a reader of the text: what a file means is the loader's to say
//! (`catalogue::open`), so a key the loader doesn't know never gets here.

/// Something in a file: with a key in a group in round or curly brackets, without in a list.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub key: Option<String>,
    pub value: Value,
    /// The comment after it on its line, and the lines of comment over it.
    pub note: String,
    pub over: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// A number, a text, a word, as written.
    Plain(String),
    /// What's in brackets, and the word before them, if there's one.
    Group(String, Vec<Entry>),
}

impl Value {
    /// The entry of a group called `key`.
    pub fn get(&self, key: &str) -> Option<&Entry> {
        match self {
            Value::Group(_, entries) => {
                (entries.iter()).find(|entry| entry.key.as_deref() == Some(key))
            }
            Value::Plain(_) => None,
        }
    }

    /// It in one line, if it's short enough for one: "14 × 5.5", "low 0, high 16".
    pub fn line(&self) -> Option<String> {
        let text = match self {
            Value::Plain(text) => text.clone(),
            Value::Group(tag, entries) => {
                let parts = (entries.iter())
                    .map(|entry| {
                        // What's said beside one of them would be lost.
                        if !entry.note.is_empty() {
                            return None;
                        }
                        let value = entry.value.line()?;
                        Some(match &entry.key {
                            Some(key) => format!("{} {value}", words(key)),
                            None => value,
                        })
                    })
                    .collect::<Option<Vec<_>>>()?;
                let within = parts.join(", ");
                match (tag.is_empty(), within.is_empty()) {
                    (true, _) => within,
                    (false, true) => tag.clone(),
                    (false, false) => format!("{tag}: {within}"),
                }
            }
        };
        (text.chars().count() <= LINE).then_some(text)
    }
}

/// The longest group shown in one line (letters).
const LINE: usize = 60;

/// A key as words: `peak_angle` is "peak angle".
pub fn words(key: &str) -> String {
    key.replace('_', " ")
}

/// Reads `text`: the comments at its top, and what it holds. The loader has read it before,
/// so what makes no sense is left out quietly.
pub fn read(text: &str) -> (String, Option<Value>) {
    let mut reader = Reader {
        left: text,
        over: Vec::new(),
        beside: String::new(),
    };
    reader.space(false);
    let about = std::mem::take(&mut reader.over).join(" ");
    let value = reader.value();
    (about, value)
}

struct Reader<'a> {
    left: &'a str,
    /// The comments passed on lines of their own since the last entry, and the one on the
    /// line of what's before it.
    over: Vec<String>,
    beside: String,
}

impl Reader<'_> {
    /// Past spaces, line ends and comments; `after`: something's before it on this line, so a
    /// comment there is about that.
    fn space(&mut self, after: bool) {
        let mut same_line = after;
        loop {
            let trimmed = self.left.trim_start();
            if self.left[..self.left.len() - trimmed.len()].contains('\n') {
                same_line = false;
            }
            self.left = trimmed;
            let Some(comment) = trimmed.strip_prefix("//") else {
                return;
            };
            let (line, rest) = comment.split_once('\n').unwrap_or((comment, ""));
            let line = line.trim().to_string();
            match same_line {
                true => self.beside = line,
                false => self.over.push(line),
            }
            self.left = rest;
            same_line = false;
        }
    }

    fn next_is(&self, c: char) -> bool {
        self.left.starts_with(c)
    }

    fn take(&mut self, bytes: usize) -> &str {
        let (taken, left) = self.left.split_at(bytes);
        self.left = left;
        taken
    }

    /// A text in quotes (without them), a word or a number.
    fn word(&mut self) -> Option<String> {
        if self.next_is('"') {
            let mut escaped = false;
            let end = self.left[1..].find(|c| {
                let ends = c == '"' && !escaped;
                escaped = c == '\\' && !escaped;
                ends
            })?;
            let text = self.take(end + 2);
            let text = text[1..=end].replace("\\\"", "\"");
            // (Its line breaks count as spaces.)
            return Some(text.split_whitespace().collect::<Vec<_>>().join(" "));
        }
        let end = (self.left)
            .find(|c: char| c.is_whitespace() || "()[]{},:/".contains(c))
            .unwrap_or(self.left.len());
        (end > 0).then(|| self.take(end).to_string())
    }

    fn value(&mut self) -> Option<Value> {
        let word = match self.left.chars().next()? {
            '(' | '[' | '{' => String::new(),
            _ => self.word()?,
        };
        if !(self.next_is('(') || self.next_is('[') || self.next_is('{')) {
            return Some(Value::Plain(word));
        }
        self.take(1);
        let mut entries: Vec<Entry> = Vec::new();
        loop {
            self.beside.clear();
            // (A comment on the line of the last entry, past its comma, is its.)
            self.space(true);
            if let Some(last) = entries.last_mut()
                && !self.beside.is_empty()
            {
                last.note = std::mem::take(&mut self.beside);
            }
            if self.next_is(')') || self.next_is(']') || self.next_is('}') {
                self.take(1);
                self.over.clear();
                return Some(Value::Group(word, entries));
            }
            if self.next_is(',') {
                self.take(1);
                continue;
            }
            let over = std::mem::take(&mut self.over).join(" ");
            let mut value = self.value()?;
            let mut key = None;
            self.space(true);
            if self.next_is(':') {
                self.take(1);
                self.space(true);
                if let Value::Plain(word) = &value {
                    key = Some(word.clone());
                }
                value = self.value()?;
            }
            entries.push(Entry {
                key,
                value,
                note: String::new(),
                over,
            });
        }
    }
}

/// What the figure `key` of a part of the kind `kind` (the word before its file's brackets) is
/// in, where the files don't say: from the structs of `catalogue/files.rs` and
/// `files/engines.rs`. Nothing where it's a share or a number of something.
pub fn unit(kind: &str, key: &str) -> &'static str {
    match (kind, key) {
        (_, "packed") => "m: length, width, height",
        (_, "mass") => "kg",
        (_, "price") => "cents",
        ("Tire", "peak_angle") => "rad, where the grip peaks",
        ("Tire", "best") => "°C, the surface with the most grip",
        ("Tire", "cold") => "of its grip, when cold",
        ("Tire", "overheat") => "K over the best, where a tenth of the grip is gone",
        ("Tire", "life") => "J of sliding that wear it through",
        ("Tire", "grip" | "rolling" | "wet") => "of a street tire's",
        ("Tire", "stiffness" | "weight") => "times what its size makes it",
        ("Tire", "load") => "index (what it carries)",
        ("Rim", "diameter") => "inches",
        ("Rim", "width") => "tenths of an inch",
        ("Rim" | "Hub", "bore") => "mm",
        ("Rim", "et") => "mm, its middle inside of the hub's face",
        ("Rim", "inset") => "mm",
        ("Hub", "face") => "mm out of its bearing",
        ("Caliper" | "MasterCylinder", "bore") => "mm, a piston's",
        ("Caliper", "servo") => "times the lining's own grip",
        ("Caliper", "takes") => "mm, its disc's diameter and thickness (a drum's inside and depth)",
        ("Caliper", "pad") => "mm, how high its pads are",
        ("Caliper", "at") => "mm, its disc's middle out of the hub's bearing",
        ("Caliper", "long" | "inside" | "outside" | "over") => "mm, its room round the disc",
        ("BrakeDisc", "diameter" | "thickness" | "bore" | "wall") => "mm",
        ("BrakeDisc", "depth") => "mm, its middle in from the hub's face",
        ("BrakeDisc", "air") => "of others of its make: cooling, standing and driving",
        ("BrakePads", "fade") => "K, where they start to fade",
        ("BrakePads", "span") => "K over that, where they've lost the most",
        ("BrakePads", "left") => "of their grip, then",
        ("BrakePads", "life") => "MJ until they're worn through",
        ("MasterCylinder", "rear") => "of the pressure to the rear brakes",
        ("BrakeBooster", "gain") => "times the foot's push",
        ("BrakeBooster", "diameter" | "depth") => "mm",
        ("BrakeDucts", "air") => "more of what driving moves past the brakes",
        ("Chassis", "brakes_at") => "m",
        ("Spring", "rate") => "N/m along it",
        ("Spring", "free") => "m with nothing on it (a leaf: its camber)",
        ("Damper", "size") => "N·s/m",
        ("AntiRollBar", "rate") => "N·m/rad a 20 mm bar gives the axle",
        ("Gearbox", "room") => "mm, the widest clutch its bellhousing takes",
        ("Gearbox", "final_drive") => "to 1",
        ("Gearbox", "torque") => "N·m its gears take for good",
        ("Gearbox", "shift_time" | "engage_time") => "s",
        ("AxleDrive", "size") => "to 1, its final drive",
        ("Clutch", "lockup") => "N·m",
        ("Clutch", "capacity") => "rpm per √(N·m)",
        ("Clutch", "torque") => "N·m it passes",
        ("Clutch", "takes") => "kJ of slipping for each N·m",
        ("Clutch", "diameter") => "mm",
        ("Differential", "limit" | "preload") => "N·m",
        ("Differential", "coupling") => "N·m for each rad/s between its sides",
        ("DriveShafts" | "PropShaft", "torque") => "N·m it takes for good",
        ("DriveShafts" | "PropShaft", "diameter") => "mm",
        ("DriveShafts" | "PropShaft", "reach") => {
            "mm between its joints, pushed together and pulled out"
        }
        ("DriveShafts", "joints") => "mm, across and long",
        ("Gearbox", "bell" | "long" | "axle") => "mm",
        ("AxleDrive", "wide" | "high" | "nose") => "mm",
        ("EngineMounts", "gearbox") => "mm the gearbox's mount can be from its bolts",
        ("Chassis", "gearbox_mount") => "m",
        ("FuelTank", "litres") => "l",
        ("FuelTank", "at") => "m behind the front axle, its fuel's weight",
        ("FuelTank", "height") => "m above the ground, its fuel's weight",
        ("FuelTank", "slosh") => "of the tank a g of cornering keeps from the pickup",
        ("FuelTank", "middle") => "m: right, up, back from the middle between the axles",
        ("FuelTank", "size") => "m: across, high, along",
        ("FuelPump", "flow") => "l/h",
        ("FuelPump", "at") => "bar, the pressure it delivers that at",
        ("FuelPump", "most") => "bar, where nothing comes through any more",
        ("Injectors", "flow") => "cc/min each, held open",
        ("Injectors", "dead") => "ms to open",
        ("DirectInjectors", "flow") => "cc/min each, held open at 100 bar",
        ("DirectInjectors", "dead") => "ms to open",
        ("HighPressurePump", "lobes") => "strokes a turn of the camshaft",
        ("HighPressurePump", "stroke") => "mm³ a stroke",
        ("HighPressurePump", "pressure") => "bar, the most in its rail",
        ("TopMounts", "further_in" | "further_out") => "degrees",
        ("TopMounts", "caster") => "degrees from the chassis' own",
        ("Bushings", "give") => "times the chassis' own",
        ("Knuckle", "lock") => "radians",
        ("Knuckle", "ackermann") => "per cent",
        ("Cluster", "speedo") => "km/h, its scale's end",
        ("Cluster", "revs") => "rpm, its scale's end",
        ("Cluster", "red") => "rpm, where its red band starts",
        ("Panel", "drag" | "downforce") => "m² (downforce: front, rear)",
        ("Panel" | "Flares", "arch") => "mm wider tires",
        ("Panel", "angle") => "degrees",
        ("Block", "radiator") => "m² and its share of the heat, on a test bench",
        ("Radiator" | "Intercooler", "width" | "height" | "thickness" | "apart") => "mm",
        ("Fans", "diameter" | "deep" | "apart") => "mm",
        ("Fans", "flow") => "m³/s, all of them",
        ("Fans", "on" | "off") => "°C of the coolant",
        ("Panel", "openings") => {
            "m² for the air: to the radiator (a bonnet's scoop), to the corners"
        }
        ("Head", "seat_angle" | "turn") => "degrees",
        ("FrontSubframe" | "RearSubframe", "wider") => "m wider track",
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_reads_as_its_figures_and_comments() {
        let text = "// Made\n// for a test.\nTurbo(\n    name: \"45 mm \\\"turbo\\\"\",\n    \
                    data: (\n        // Its wheel.\n        wheel: (\n            diameter: 44.7, \
                    // mm\n            efficiency: 0.74,\n        ),\n        sizes: [1, (2, 3)],\n\
                    \u{20}       coupling: Reactive(stiffness: 2.0), // N/m\n    ),\n)\n";
        let (about, value) = read(text);
        assert_eq!(about, "Made for a test.");
        let value = value.unwrap();
        assert!(matches!(&value, Value::Group(tag, _) if tag == "Turbo"));
        let name = &value.get("name").unwrap().value;
        assert_eq!(name.line().unwrap(), "45 mm \"turbo\"");
        let data = &value.get("data").unwrap().value;
        let wheel = data.get("wheel").unwrap();
        assert_eq!(wheel.over, "Its wheel.");
        // Not in one line: its note would be lost.
        assert_eq!(wheel.value.line(), None);
        let diameter = wheel.value.get("diameter").unwrap();
        assert_eq!(
            (diameter.value.line().unwrap().as_str(), &*diameter.note),
            ("44.7", "mm")
        );
        assert_eq!(wheel.value.get("efficiency").unwrap().note, "");
        assert_eq!(data.get("sizes").unwrap().value.line().unwrap(), "1, 2, 3");
        let coupling = data.get("coupling").unwrap();
        assert_eq!(coupling.value.line().unwrap(), "Reactive: stiffness 2.0");
        assert_eq!(coupling.note, "N/m");
    }

    /// Every file of the repo's catalogue reads to its end, whatever's in it.
    #[test]
    fn every_file_of_the_repo_reads() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("catalogue");
        for file in crate::catalogue::open(&dir).unwrap().files {
            let (_, value) = read(&file.text);
            let Some(Value::Group(_, entries)) = value else {
                panic!("{}: nothing read", file.path);
            };
            assert!(!entries.is_empty(), "{}", file.path);
        }
    }
}
