//! Names for a place that isn't anywhere. Made up, all of them.

use std::collections::HashSet;

use atlas_core::format::{Kind, Road};

/// Dice that always fall the same way for the same seed.
#[derive(Clone)]
pub struct Dice(u64);

impl Dice {
    pub fn new(seed: u64) -> Self { Self(seed ^ 0x9E37_79B9_7F4A_7C15) }

    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ z >> 30).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ z >> 27).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ z >> 31
    }

    pub fn upto(&mut self, n: usize) -> usize { (self.next() % n.max(1) as u64) as usize }

    /// From 0 to 1.
    pub fn part(&mut self) -> f64 { (self.next() >> 11) as f64 / (1u64 << 53) as f64 }

    pub fn range(&mut self, a: f64, b: f64) -> f64 { a + (b - a) * self.part() }

    pub fn chance(&mut self, p: f64) -> bool { self.part() < p }

    pub fn pick<'a, T>(&mut self, from: &'a [T]) -> &'a T { &from[self.upto(from.len())] }
}

const TOWNS: &[&str] = &[
    "Harrowmere", "Tansy Quay", "Orlock", "Quillhaven", "Marrowick", "Dunnet Ferrow", "Sallowby", "Eskerton", "Pellamouth", "Wrensford",
    "Thistleby", "Corran Vale", "Ambleside Nook", "Hollin Cross", "Ravelsea", "Bracken Hythe", "Oxley Marl", "Fennimore", "Gorsewell",
    "Saint Orlo", "Tillwick", "Lanternby", "Upper Quern", "Nether Quern", "Widdershaw", "Candlewell", "Mossary", "Peveril Sands", "Aldermoor",
    "Skelbeck", "Inch Marrow", "Copperholt", "Larkness", "Dovestone", "Rushmere End", "Farrowdale", "Kettlebrook", "Osmery", "Tolland Reach",
    "Hazelhythe", "Brindle Cove", "Swanby", "Mistleford", "Yarrowgate", "Elmstrand", "Cinderwick", "Pennyrigg", "Great Tarn", "Little Tarn",
    "Winterholm", "Snapeshore", "Foxhollow", "Barrowby", "Merrin Head", "Selkie Bay", "Loomstead", "Crannock", "Buttergill", "Ashenbury",
    "Drumlow", "Heronsgate", "Otterspool", "Plumstone", "Quarrel Hill", "Reedham Lock", "Starling Green", "Thornaby Fell", "Umberleigh",
    "Vellacott", "Withy Bridge", "Applegarth", "Beacon Rise", "Cuckoo Mill", "Damson Row", "Ember Cross", "Flaxby", "Gullane Point",
    "Honeychurch", "Ivelet", "Juniper Knott", "Kelp Harbour", "Lowsand", "Mallard End", "Nettlecombe", "Orchard Leigh", "Pike Rigg",
];

const ROOTS: &[&str] = &[
    "Mill", "Lantern", "Heron", "Orchard", "Chandler", "Cooper", "Tanner", "Weaver", "Thatcher", "Saddler", "Glover", "Potter", "Baker",
    "Ropewalk", "Anchor", "Compass", "Sextant", "Barnacle", "Limpet", "Cockle", "Mackerel", "Herring", "Pilchard", "Gannet", "Puffin", "Curlew",
    "Plover", "Dunlin", "Lapwing", "Kestrel", "Merlin", "Osprey", "Swallow", "Martin", "Swift", "Finch", "Linnet", "Siskin", "Wren", "Robin",
    "Thrush", "Starling", "Magpie", "Jackdaw", "Rook", "Raven", "Owl", "Fox", "Badger", "Otter", "Hare", "Stoat", "Hedgehog", "Vole", "Hart",
    "Oak", "Ash", "Elm", "Beech", "Birch", "Alder", "Hazel", "Rowan", "Willow", "Poplar", "Aspen", "Maple", "Hornbeam", "Yew", "Holly", "Juniper",
    "Hawthorn", "Blackthorn", "Elder", "Bramble", "Briar", "Dogrose", "Honeysuckle", "Ivy", "Fern", "Bracken", "Heather", "Gorse", "Broom",
    "Thistle", "Nettle", "Clover", "Vetch", "Yarrow", "Tansy", "Sorrel", "Mallow", "Campion", "Teasel", "Bluebell", "Primrose", "Cowslip",
    "Foxglove", "Harebell", "Samphire", "Marram", "Sedge", "Rush", "Reed", "Flax", "Barley", "Rye", "Oat", "Hop", "Apple", "Pear", "Plum",
    "Damson", "Quince", "Medlar", "Cherry", "Walnut", "Chestnut", "Almond", "Fig", "Mulberry", "Slate", "Flint", "Granite", "Marl", "Chalk",
    "Copper", "Tin", "Pewter", "Silver", "Iron", "Amber", "Jet", "Coral", "Pearl", "Cinder", "Ember", "Beacon", "Candle", "Tallow", "Lamplighter",
    "Bell", "Chapel", "Abbey", "Priory", "Cloister", "Pilgrim", "Tithe", "Market", "Fair", "Butter", "Honey", "Pepper", "Salt", "Vinegar", "Ginger",
    "Cider", "Malt", "Windlass", "Capstan", "Tiller", "Rudder", "Spinnaker", "Halyard", "Cutter", "Ketch", "Lugger", "Schooner", "Ferryman",
    "Pilot", "Harbour", "Quay", "Tide", "Ebb", "Shoal", "Strand", "Cliff", "Cove", "Dune", "Moor", "Fell", "Tarn", "Beck", "Brook", "Spring",
    "Well", "Pump", "Bridge", "Ford", "Weir", "Lock", "Sluice", "Wharf", "Kiln", "Forge", "Anvil", "Bobbin", "Shuttle", "Loom", "Spindle",
    "Thimble", "Needle", "Button", "Ribbon", "Inkwell", "Quill", "Parchment", "Almanac", "Orrery", "Pendulum", "Sundial", "Hourglass", "Midsummer",
    "Michaelmas", "Candlemas", "Lammas", "Twelfth", "Morrow", "North", "South", "East", "West", "Upper", "Lower", "Long", "Short", "Broad", "Crooked",
    "Old Post", "Green Dragon", "White Hart", "Seven Stars", "Three Tuns", "Half Moon", "Blue Boar", "Dancing Bear",
];

/// Family names that no family has, as far as anybody knows.
const PEOPLE: &[&str] = &[
    "Orlo", "Pellam", "Quennet", "Marrow", "Ferrow", "Tolland", "Vellacott", "Skerrit", "Brannock", "Tressel", "Hollin", "Wexcombe", "Larrimer",
    "Osmery", "Peverane", "Dunnet", "Crannage", "Sallowell", "Thornwick", "Ambrey", "Corranby", "Eskridge", "Fennimar", "Gorseley", "Haverill",
    "Ivelock", "Jessamer", "Kettleby", "Lornegate", "Mistlewood", "Nethercroft", "Oxlade", "Pinnock", "Quarrell", "Ravenell", "Selwick",
    "Tillary", "Umberton", "Verrinder", "Widdowson", "Yarrell", "Zennick", "Applecroft", "Buttergate", "Copperthwaite", "Dovecot", "Elverson",
    "Farthingale", "Garrowby", "Honeyball", "Inchcape", "Junniper", "Kestwick", "Lanternell", "Merriwick", "Nightingold", "Ottershaw", "Pennywell",
    "Quillery", "Rushbrook", "Silverlock", "Tanglewood", "Underhay", "Violetta", "Winterbourne", "Yewdale",
];

fn ends(road: Road, core: bool, dead_end: bool) -> &'static [&'static str] {
    match road {
        Road::Motorway | Road::Main => &["Road", "Street", "Avenue"],
        Road::Second => &["Road", "Street", "Avenue", "Way", "Parade"],
        Road::Service => &["Mews", "Yard", "Court"],
        Road::Path => &["Walk", "Path", "Passage", "Cut"],
        Road::Steps => &["Steps", "Stairs"],
        _ if dead_end => &["Close", "Close", "Court", "End", "Place", "Croft"],
        _ if core => &["Street", "Street", "Street", "Lane", "Row", "Street", "Hill", "Passage", "Lane"],
        _ => &["Road", "Street", "Avenue", "Lane", "Drive", "Way", "Terrace", "Gardens", "Grove", "Crescent", "Rise", "Road", "Road"],
    }
}

/// Hands out names, none twice in the same town.
pub struct Namer {
    towns: Vec<&'static str>,
    used: HashSet<(usize, String)>,
}

impl Namer {
    pub fn new(dice: &mut Dice) -> Self {
        let mut towns = TOWNS.to_vec();
        // The first few stay first: they are the big ones, and read best large.
        for i in (10..towns.len()).rev() {
            let j = 9 + dice.upto(i - 9);
            towns.swap(i, j);
        }
        towns.reverse();
        Self { towns, used: HashSet::new() }
    }

    pub fn town(&mut self, dice: &mut Dice) -> String {
        match self.towns.pop() {
            Some(t) => t.into(),
            None => loop {
                let name = format!("{}{}", dice.pick(PEOPLE), dice.pick(&["by", "wick", "ton", "ham", "stead", " End", " Green", " Cross"]));
                if self.used.insert((usize::MAX, name.clone())) {
                    return name;
                }
            },
        }
    }

    pub fn street(&mut self, dice: &mut Dice, town: usize, road: Road, core: bool, dead_end: bool) -> String {
        for round in 0.. {
            let end = dice.pick(ends(road, core, dead_end));
            let name = match dice.upto(20) + round / 40 {
                0..=11 => format!("{} {end}", dice.pick(ROOTS)),
                12..=17 => format!("{} {end}", dice.pick(PEOPLE)),
                18 | 19 => format!("Saint {}'s {end}", dice.pick(PEOPLE)),
                _ => format!("{} {} {end}", dice.pick(&["Old", "New", "Little", "Great", "Upper", "Lower"]), dice.pick(ROOTS)),
            };
            if self.used.insert((town, name.clone())) {
                return name;
            }
        }
        String::new()
    }

    pub fn thing(&mut self, dice: &mut Dice, kind: Kind, town: &str) -> String {
        for _ in 0..200 {
            let (root, who) = (*dice.pick(ROOTS), *dice.pick(PEOPLE));
            let name = match kind {
                Kind::Library => if dice.chance(0.5) { format!("{town} Library") } else { format!("{who} Library") },
                Kind::Church => format!("Saint {who}'s"),
                Kind::School => format!("{root} School"),
                Kind::Pub => match dice.upto(3) {
                    0 => format!("The {root} and {}", dice.pick(&["Anchor", "Lantern", "Barrel", "Whistle", "Crown", "Kettle"])),
                    1 => format!("The {} {}", dice.pick(&["Quiet", "Jolly", "Sleeping", "Lost", "Lucky", "Old"]), dice.pick(&["Heron", "Otter", "Pilot", "Lamplighter", "Badger", "Ferryman", "Hare"])),
                    _ => format!("The {who} Arms"),
                },
                Kind::Cafe => format!("{} {}", dice.pick(&["Blue", "Little", "Copper", "Corner", "Sunday", "Paper"]), dice.pick(&["Kettle", "Teapot", "Spoon", "Saucer", "Cup", "Crumb"])),
                Kind::Restaurant => format!("{}", dice.pick(&["The Long Table", "Salt and Smoke", "The Net Loft", "Seven Plates", "The Oyster Shed", "Table Nine", "The Copper Pan", "The Slow Goose"])),
                Kind::Bakery => format!("{who}'s Bakery"),
                Kind::Shop => format!("{who} and {}", dice.pick(&["Daughters", "Sons", "Friends", "Sister", "Company"])),
                Kind::Pharmacy => format!("{who}'s Pharmacy"),
                Kind::Hospital => format!("{town} Hospital"),
                Kind::Doctor => format!("{root} Surgery"),
                Kind::Museum => format!("Museum of {}", dice.pick(&["Clocks", "Small Boats", "Lost Letters", "Lighthouses", "Weather", "Knots", "Maps", "Kites", "Buttons"])),
                Kind::Theatre => format!("{} Theatre", dice.pick(&["Royal", "Lantern", "Harbour", "Pocket", "Old Rope"])),
                Kind::Hotel => format!("{} Hotel", dice.pick(&["Harbour", "Grand", "Lighthouse", "Seaview", "Station", "Half Moon"])),
                Kind::Windmill => format!("{who}'s Mill"),
                Kind::Castle => format!("{who} Castle"),
                Kind::Park => format!("{} {}", if dice.chance(0.5) { root } else { who }, dice.pick(&["Park", "Gardens", "Green", "Common", "Fields"])),
                Kind::Wood => format!("{} {}", if dice.chance(0.6) { root } else { who }, dice.pick(&["Wood", "Forest", "Copse", "Spinney", "Holt", "Hanger"])),
                Kind::Water => format!("{} {}", if dice.chance(0.6) { root } else { who }, dice.pick(&["Water", "Mere", "Tarn", "Loch"])),
                Kind::Beach => format!("{root} {}", dice.pick(&["Sands", "Beach", "Strand"])),
                Kind::Hill => format!("{} {}", if dice.chance(0.6) { root } else { who }, dice.pick(&["Fell", "Hill", "Pike", "Tor", "Crag", "Down", "Beacon"])),
                Kind::Bay => format!("{} {}", if dice.chance(0.6) { root } else { who }, dice.pick(&["Bay", "Sound", "Bight", "Roads"])),
                Kind::River => format!("River {}", dice.pick(&["Orl", "Quern", "Tolland", "Esk Marrow", "Sallow", "Wenning", "Isbourne", "Larrow", "Pell", "Merrin", "Yarrel", "Corran", "Dunn", "Ferrow", "Thessaly"])),
                Kind::Viewpoint => format!("{who}'s Seat"),
                Kind::Campsite => format!("{root} Meadow"),
                Kind::Monument => format!("{who} Stone"),
                Kind::Fountain => format!("{root} Fountain"),
                Kind::BicycleShop => format!("{who} Cycles"),
                Kind::Bank => format!("Bank of {town}"),
                Kind::TownHall => format!("{town} Town Hall"),
                Kind::PostOffice => format!("{town} Post Office"),
                Kind::Police => format!("{town} Police"),
                Kind::Market => format!("{} Market", dice.pick(&["Butter", "Corn", "Fish", "Flower", "Covered", "Saturday"])),
                Kind::Playground => format!("{root} Playground"),
                Kind::Toilets | Kind::BusStop => return String::new(),
                _ => format!("{who} {}", kind.name()),
            };
            if self.used.insert((usize::MAX - 1, name.clone())) {
                return name;
            }
        }
        String::new()
    }
}
