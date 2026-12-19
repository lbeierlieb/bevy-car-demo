//! What the ground under a tire is made of: how well it grips and how much it holds the
//! wheel back. Roads grip well; everything off them deliberately poorly (it's not an
//! off-road game).

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Surface {
    #[default]
    Asphalt,
    /// Paving stones, setts, concrete lanes with grass between.
    Cobbles,
    Gravel,
    /// Unpaved earth and grass tracks.
    Dirt,
    /// Meadows, gardens, verges.
    Grass,
    Field,
    Forest,
    Water,
    /// A pitch's artificial turf: a little worse than grass, but firm.
    Turf,
}

impl Surface {
    pub const ALL: [Surface; 9] = [
        Surface::Asphalt,
        Surface::Cobbles,
        Surface::Gravel,
        Surface::Dirt,
        Surface::Grass,
        Surface::Field,
        Surface::Forest,
        Surface::Water,
        Surface::Turf,
    ];

    /// Share of the tire's grip on dry asphalt.
    pub fn grip(self) -> f32 {
        match self {
            Surface::Asphalt => 1.0,
            Surface::Cobbles => 0.85,
            Surface::Gravel => 0.65,
            Surface::Dirt => 0.6,
            Surface::Grass => 0.45,
            Surface::Field => 0.45,
            Surface::Forest => 0.5,
            Surface::Water => 0.5,
            Surface::Turf => 0.4,
        }
    }

    /// Share of its dry grip a street tire keeps on it soaked (see `grip_in`): paving
    /// and cobbles' smooth stones least, loose gravel hardly any less.
    pub fn wet(self) -> f32 {
        match self {
            Surface::Asphalt => 0.75,
            Surface::Cobbles => 0.6,
            Surface::Gravel => 0.9,
            Surface::Dirt => 0.65,
            Surface::Grass => 0.6,
            Surface::Field => 0.65,
            Surface::Forest => 0.7,
            Surface::Water => 1.0,
            Surface::Turf => 0.8,
        }
    }

    /// Share of the tire's grip on dry asphalt (as `grip`) with the ground `wet` (0 dry,
    /// 1 soaked), for a rubber keeping `rubber` of a street tire's grip in the wet
    /// (`Compound::wet`); never more than dry. Dry, exactly `grip`.
    pub fn grip_in(self, wet: f32, rubber: f32) -> f32 {
        let soaked = (self.wet() * rubber).min(1.0);
        self.grip() * (1.0 - wet * (1.0 - soaked))
    }

    /// Rolling resistance, times the tire's on asphalt (soft ground gives way under it).
    pub fn rolling(self) -> f32 {
        match self {
            Surface::Asphalt => 1.0,
            Surface::Cobbles => 1.5,
            Surface::Gravel => 2.5,
            Surface::Dirt => 4.0,
            Surface::Grass => 6.0,
            Surface::Field => 10.0,
            Surface::Forest => 6.0,
            Surface::Water => 3.0,
            Surface::Turf => 3.0,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Surface::Asphalt => "asphalt",
            Surface::Cobbles => "cobbles",
            Surface::Gravel => "gravel",
            Surface::Dirt => "dirt",
            Surface::Grass => "grass",
            Surface::Field => "field",
            Surface::Forest => "forest",
            Surface::Water => "water",
            Surface::Turf => "artificial turf",
        }
    }
}

impl crate::snapshot::Snapshot for Surface {
    fn save(&self, out: &mut Vec<u8>) {
        out.push(*self as u8);
    }
    fn load(&mut self, r: &mut crate::net::wire::Reader) -> Option<()> {
        *self = *Self::ALL.get(usize::from(r.get::<u8>()?))?;
        Some(())
    }
}
