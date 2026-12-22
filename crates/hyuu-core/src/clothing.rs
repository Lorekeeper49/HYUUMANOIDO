//! Clothing options: what a character wears and how each garment looks.
//!
//! A garment is one of:
//! - **designed in the program** (`t_shirt`, `trousers`, `dress`...): built on
//!   the body's own surface from its settings, so it fits every body;
//! - an **asset**: `builtin:<id>`, a garment from the asset pack (MakeHuman's
//!   CC0 clothes), or `user:<id>`, a `.hyuugarment` file the user imported
//!   (see [`crate::garment`]).
//!
//! Most settings are optional: `None` means "the usual value for this kind of
//! garment" ([`Design::resolve`], [`Fabric::resolve`]), so files and presets
//! only store what differs. Geometry is built by [`crate::dress`].

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::color::Rgb;
use crate::spec::VALUE_LIMIT;

/// Most garments a character can wear at once.
pub const MAX_GARMENTS: usize = 24;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Clothing {
    /// Worn garments. Layers decide what goes over what; within a layer, later garments go on top.
    pub garments: Vec<Garment>,
}

impl Clothing {
    pub fn is_empty(&self) -> bool {
        self.garments.is_empty()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GarmentKind {
    #[default]
    TShirt,
    Shirt,
    TankTop,
    Sweater,
    Hoodie,
    Jacket,
    Coat,
    Robe,
    Trousers,
    Shorts,
    Leggings,
    Skirt,
    Dress,
    Bodysuit,
    Swimsuit,
    Briefs,
    Boxers,
    Bra,
    Socks,
    Shoes,
    Boots,
    Gloves,
    Beanie,
    Cap,
    /// A modelled garment: see [`Garment::asset`].
    Asset,
}

impl GarmentKind {
    pub const DESIGNED: [GarmentKind; 24] = [
        GarmentKind::TShirt,
        GarmentKind::Shirt,
        GarmentKind::TankTop,
        GarmentKind::Sweater,
        GarmentKind::Hoodie,
        GarmentKind::Jacket,
        GarmentKind::Coat,
        GarmentKind::Robe,
        GarmentKind::Trousers,
        GarmentKind::Shorts,
        GarmentKind::Leggings,
        GarmentKind::Skirt,
        GarmentKind::Dress,
        GarmentKind::Bodysuit,
        GarmentKind::Swimsuit,
        GarmentKind::Briefs,
        GarmentKind::Boxers,
        GarmentKind::Bra,
        GarmentKind::Socks,
        GarmentKind::Shoes,
        GarmentKind::Boots,
        GarmentKind::Gloves,
        GarmentKind::Beanie,
        GarmentKind::Cap,
    ];

    pub fn label(self) -> &'static str {
        match self {
            GarmentKind::TShirt => "T-shirt",
            GarmentKind::Shirt => "Shirt",
            GarmentKind::TankTop => "Tank top",
            GarmentKind::Sweater => "Sweater",
            GarmentKind::Hoodie => "Hoodie",
            GarmentKind::Jacket => "Jacket",
            GarmentKind::Coat => "Coat",
            GarmentKind::Robe => "Robe",
            GarmentKind::Trousers => "Trousers",
            GarmentKind::Shorts => "Shorts",
            GarmentKind::Leggings => "Leggings",
            GarmentKind::Skirt => "Skirt",
            GarmentKind::Dress => "Dress",
            GarmentKind::Bodysuit => "Bodysuit",
            GarmentKind::Swimsuit => "Swimsuit",
            GarmentKind::Briefs => "Briefs",
            GarmentKind::Boxers => "Boxers",
            GarmentKind::Bra => "Bra",
            GarmentKind::Socks => "Socks",
            GarmentKind::Shoes => "Shoes",
            GarmentKind::Boots => "Boots",
            GarmentKind::Gloves => "Gloves",
            GarmentKind::Beanie => "Beanie",
            GarmentKind::Cap => "Cap",
            GarmentKind::Asset => "Garment",
        }
    }

    /// Group for the editor's "Add garment" menu.
    pub fn group(self) -> &'static str {
        use GarmentKind::*;
        match self {
            TShirt | Shirt | TankTop | Sweater | Hoodie | Jacket | Coat | Robe => "Tops and coats",
            Trousers | Shorts | Leggings | Skirt => "Bottoms",
            Dress | Bodysuit | Swimsuit => "Dresses and suits",
            Briefs | Boxers | Bra => "Underwear",
            Socks | Shoes | Boots => "Legwear and shoes",
            Gloves | Beanie | Cap => "Hands and head",
            Asset => "Modelled",
        }
    }

    pub fn default_layer(self) -> Layer {
        use GarmentKind::*;
        match self {
            Briefs | Boxers | Bra | Socks => Layer::Underwear,
            Sweater | Hoodie | Jacket => Layer::Outer,
            Coat | Robe => Layer::Coat,
            Shoes | Boots | Gloves | Beanie | Cap => Layer::Accessory,
            _ => Layer::Base,
        }
    }

    /// Shoes and boots: their soles lift the character off the ground.
    pub fn is_footwear(self) -> bool {
        matches!(self, GarmentKind::Shoes | GarmentKind::Boots)
    }

    /// Which design settings the editor shows for this kind.
    pub fn settings(self) -> &'static [&'static str] {
        use GarmentKind::*;
        match self {
            TShirt | Shirt | Sweater => &["sleeve_length", "length", "neckline", "neck_width", "v_neck", "fit", "thickness_mm", "cuffs", "flare", "slit"],
            TankTop => &["length", "neckline", "neck_width", "v_neck", "fit", "thickness_mm"],
            Hoodie => &["sleeve_length", "length", "neckline", "fit", "thickness_mm", "cuffs", "hood"],
            Jacket => &["sleeve_length", "length", "open_front", "neckline", "fit", "thickness_mm", "cuffs", "hood", "flare"],
            Coat | Robe => &["sleeve_length", "sleeve_flare", "length", "open_front", "neckline", "v_neck", "fit", "thickness_mm", "flare", "slit", "hood"],
            Trousers | Shorts | Leggings => &["length", "waist", "fit", "flare", "thickness_mm", "cuffs"],
            Skirt => &["length", "waist", "fit", "flare", "slit", "thickness_mm"],
            Dress => &["sleeve_length", "sleeve_flare", "length", "neckline", "neck_width", "v_neck", "fit", "flare", "slit", "thickness_mm"],
            Bodysuit => &["sleeve_length", "length", "neckline", "neck_width", "v_neck", "fit", "thickness_mm"],
            Swimsuit => &["neckline", "neck_width", "v_neck", "length", "thickness_mm"],
            Briefs | Boxers => &["length", "waist", "fit", "thickness_mm"],
            Bra => &["length", "straps", "thickness_mm"],
            Socks => &["length", "thickness_mm"],
            Shoes | Boots => &["length", "sole_cm", "fit", "thickness_mm"],
            Gloves => &["length", "fit", "thickness_mm"],
            Beanie | Cap => &["length", "fit", "thickness_mm"],
            Asset => &[],
        }
    }
}

/// Every designed kind with its settings and usual values, for the editor (JSON array).
pub fn kinds_json() -> serde_json::Value {
    GarmentKind::DESIGNED
        .iter()
        .map(|&k| {
            let f = Fabric::default().resolve(k);
            serde_json::json!({
                "kind": k,
                "label": k.label(),
                "group": k.group(),
                "layer": k.default_layer(),
                "settings": k.settings(),
                "design": DesignValues::for_kind(k),
                "material": f.material,
                "color": f.color,
            })
        })
        .collect()
}

/// What goes over what. Each layer sits just outside the ones under it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Layer {
    Underwear,
    #[default]
    Base,
    Outer,
    Coat,
    /// Shoes, gloves, hats.
    Accessory,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Garment {
    pub kind: GarmentKind,
    /// For `kind: asset`: `builtin:<id>` (from the asset pack) or `user:<id>`
    /// (an imported `.hyuugarment`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    /// Shown name; empty = the kind's or asset's name.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// `None` = the usual layer for the kind.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layer: Option<Layer>,
    pub design: Design,
    pub fabric: Fabric,
    /// Hide the body where this garment covers it (saves triangles and stops skin poking through).
    pub hide_body: bool,
}

impl Default for Garment {
    fn default() -> Self {
        Garment { kind: GarmentKind::TShirt, asset: None, name: String::new(), layer: None, design: Design::default(), fabric: Fabric::default(), hide_body: true }
    }
}

impl Garment {
    pub fn designed(kind: GarmentKind) -> Garment {
        Garment { kind, ..Garment::default() }
    }

    pub fn layer(&self) -> Layer {
        self.layer.unwrap_or(self.kind.default_layer())
    }
}

/// Shape settings of a designed garment. `None` = the usual value for the kind.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Design {
    /// How far down it goes. Tops, skirts and dresses: 0 = cropped under the
    /// bust, 0.3 = hips, 0.6 = knee, 1 = ankle. Trousers: 0 = crotch, 1 =
    /// ankle. Socks and boots: shaft, 1 = knee. Gloves: cuff, 1 = elbow.
    /// Hats: how far down the head. Bras: band depth.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub length: Option<f32>,
    /// 0 = sleeveless, 1 = to the wrist.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sleeve_length: Option<f32>,
    /// Bell sleeves: how much the sleeves widen towards the end.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sleeve_flare: Option<f32>,
    /// Neckline depth: 0 = at the neck, 1 = deep plunge.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub neckline: Option<f32>,
    /// 0 = close round the neck, 1 = wide (boat neck, straps).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub neck_width: Option<f32>,
    /// 0 = round, 1 = V.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub v_neck: Option<f32>,
    /// Waistband height: 0 = low on the hips, 1 = high (above the navel).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waist: Option<f32>,
    /// 0 = skin-tight, 1 = loose; past 1 is baggy.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fit: Option<f32>,
    /// Fabric thickness in millimetres.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thickness_mm: Option<f32>,
    /// How much the hem widens (skirts, dresses, coats, bell-bottoms).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flare: Option<f32>,
    /// Side slit height: 0 = none, 1 = up to the hip.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slit: Option<f32>,
    /// Open front (jackets, coats): 0 = closed, 1 = wide open.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub open_front: Option<f32>,
    /// Ribbed cuffs and waistbands: 0 = none, 1 = snug bands.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cuffs: Option<f32>,
    /// Sole thickness of shoes and boots, cm. Raises the character; the
    /// entered height is still measured barefoot.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sole_cm: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hood: Option<bool>,
    /// Shoulder straps (bras, swimsuits, dresses).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub straps: Option<bool>,
}

/// [`Design`] with every value filled in.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct DesignValues {
    pub length: f32,
    pub sleeve_length: f32,
    pub sleeve_flare: f32,
    pub neckline: f32,
    pub neck_width: f32,
    pub v_neck: f32,
    pub waist: f32,
    pub fit: f32,
    pub thickness_mm: f32,
    pub flare: f32,
    pub slit: f32,
    pub open_front: f32,
    pub cuffs: f32,
    pub sole_cm: f32,
    pub hood: bool,
    pub straps: bool,
}

impl DesignValues {
    const BASE: DesignValues = DesignValues {
        length: 0.3,
        sleeve_length: 0.0,
        sleeve_flare: 0.0,
        neckline: 0.05,
        neck_width: 0.1,
        v_neck: 0.0,
        waist: 0.45,
        fit: 0.3,
        thickness_mm: 1.2,
        flare: 0.0,
        slit: 0.0,
        open_front: 0.0,
        cuffs: 0.0,
        sole_cm: 0.0,
        hood: false,
        straps: false,
    };

    /// The usual values for a kind of garment.
    pub fn for_kind(kind: GarmentKind) -> DesignValues {
        use GarmentKind::*;
        let b = DesignValues::BASE;
        match kind {
            TShirt => DesignValues { sleeve_length: 0.33, ..b },
            Shirt => DesignValues { sleeve_length: 1.0, length: 0.34, neckline: 0.18, v_neck: 0.8, neck_width: 0.15, ..b },
            TankTop => DesignValues { neckline: 0.25, neck_width: 0.65, fit: 0.15, ..b },
            Sweater => DesignValues { sleeve_length: 1.0, length: 0.3, neckline: 0.0, fit: 0.4, thickness_mm: 3.5, cuffs: 0.6, ..b },
            Hoodie => DesignValues { sleeve_length: 1.0, length: 0.3, neckline: 0.0, fit: 0.45, thickness_mm: 3.0, cuffs: 0.7, hood: true, ..b },
            Jacket => DesignValues { sleeve_length: 1.0, length: 0.31, neckline: 0.1, open_front: 0.25, fit: 0.5, thickness_mm: 2.5, ..b },
            Coat => DesignValues { sleeve_length: 1.0, length: 0.68, neckline: 0.1, open_front: 0.12, fit: 0.6, thickness_mm: 5.0, flare: 0.2, ..b },
            Robe => DesignValues { sleeve_length: 0.95, sleeve_flare: 0.6, length: 0.97, neckline: 0.25, v_neck: 1.0, fit: 0.6, thickness_mm: 2.0, flare: 0.25, ..b },
            Trousers => DesignValues { length: 1.0, waist: 0.4, fit: 0.3, thickness_mm: 1.8, ..b },
            Shorts => DesignValues { length: 0.32, waist: 0.4, fit: 0.45, thickness_mm: 1.6, ..b },
            Leggings => DesignValues { length: 0.97, waist: 0.5, fit: 0.0, thickness_mm: 0.6, ..b },
            Skirt => DesignValues { length: 0.52, waist: 0.5, fit: 0.3, flare: 0.3, thickness_mm: 1.2, ..b },
            Dress => DesignValues { length: 0.6, neckline: 0.18, neck_width: 0.55, fit: 0.2, flare: 0.35, straps: true, ..b },
            Bodysuit => DesignValues { sleeve_length: 1.0, length: 1.0, neckline: 0.0, fit: 0.0, thickness_mm: 0.6, ..b },
            Swimsuit => DesignValues { neckline: 0.25, neck_width: 0.6, fit: 0.0, thickness_mm: 0.8, length: 0.0, straps: true, ..b },
            Briefs => DesignValues { length: 0.0, waist: 0.15, fit: 0.0, thickness_mm: 0.8, ..b },
            Boxers => DesignValues { length: 0.25, waist: 0.25, fit: 0.3, thickness_mm: 1.0, ..b },
            Bra => DesignValues { length: 0.5, fit: 0.0, thickness_mm: 1.5, straps: true, ..b },
            Socks => DesignValues { length: 0.35, fit: 0.0, thickness_mm: 1.0, ..b },
            Shoes => DesignValues { length: 0.0, fit: 0.15, thickness_mm: 2.5, sole_cm: 2.5, ..b },
            Boots => DesignValues { length: 0.85, fit: 0.2, thickness_mm: 3.0, sole_cm: 3.0, ..b },
            Gloves => DesignValues { length: 0.1, fit: 0.0, thickness_mm: 1.0, ..b },
            Beanie => DesignValues { length: 0.4, fit: 0.5, thickness_mm: 3.0, ..b },
            Cap => DesignValues { length: 0.0, fit: 0.2, thickness_mm: 1.5, ..b },
            Asset => b,
        }
    }
}

impl Design {
    pub fn resolve(&self, kind: GarmentKind) -> DesignValues {
        let d = DesignValues::for_kind(kind);
        DesignValues {
            length: self.length.unwrap_or(d.length),
            sleeve_length: self.sleeve_length.unwrap_or(d.sleeve_length),
            sleeve_flare: self.sleeve_flare.unwrap_or(d.sleeve_flare),
            neckline: self.neckline.unwrap_or(d.neckline),
            neck_width: self.neck_width.unwrap_or(d.neck_width),
            v_neck: self.v_neck.unwrap_or(d.v_neck),
            waist: self.waist.unwrap_or(d.waist),
            fit: self.fit.unwrap_or(d.fit),
            thickness_mm: self.thickness_mm.unwrap_or(d.thickness_mm),
            flare: self.flare.unwrap_or(d.flare),
            slit: self.slit.unwrap_or(d.slit),
            open_front: self.open_front.unwrap_or(d.open_front),
            cuffs: self.cuffs.unwrap_or(d.cuffs),
            sole_cm: self.sole_cm.unwrap_or(d.sole_cm),
            hood: self.hood.unwrap_or(d.hood),
            straps: self.straps.unwrap_or(d.straps),
        }
    }

    fn numbers(&self) -> [(&'static str, Option<f32>); 14] {
        [
            ("length", self.length),
            ("sleeve_length", self.sleeve_length),
            ("sleeve_flare", self.sleeve_flare),
            ("neckline", self.neckline),
            ("neck_width", self.neck_width),
            ("v_neck", self.v_neck),
            ("waist", self.waist),
            ("fit", self.fit),
            ("thickness_mm", self.thickness_mm),
            ("flare", self.flare),
            ("slit", self.slit),
            ("open_front", self.open_front),
            ("cuffs", self.cuffs),
            ("sole_cm", self.sole_cm),
        ]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FabricKind {
    #[default]
    Cotton,
    Denim,
    Knit,
    Wool,
    Leather,
    Silk,
    Latex,
    Metal,
    ChainMail,
}

impl FabricKind {
    pub const ALL: [FabricKind; 9] = [
        FabricKind::Cotton,
        FabricKind::Denim,
        FabricKind::Knit,
        FabricKind::Wool,
        FabricKind::Leather,
        FabricKind::Silk,
        FabricKind::Latex,
        FabricKind::Metal,
        FabricKind::ChainMail,
    ];

    pub fn label(self) -> &'static str {
        match self {
            FabricKind::Cotton => "Cotton",
            FabricKind::Denim => "Denim",
            FabricKind::Knit => "Knit",
            FabricKind::Wool => "Wool",
            FabricKind::Leather => "Leather",
            FabricKind::Silk => "Silk / satin",
            FabricKind::Latex => "Latex",
            FabricKind::Metal => "Metal",
            FabricKind::ChainMail => "Chain mail",
        }
    }

    /// (roughness, sheen, metalness)
    pub fn surface(self) -> (f32, f32, f32) {
        match self {
            FabricKind::Cotton => (0.85, 0.35, 0.0),
            FabricKind::Denim => (0.8, 0.25, 0.0),
            FabricKind::Knit => (0.9, 0.5, 0.0),
            FabricKind::Wool => (0.95, 0.6, 0.0),
            FabricKind::Leather => (0.5, 0.0, 0.0),
            FabricKind::Silk => (0.3, 0.8, 0.0),
            FabricKind::Latex => (0.15, 0.0, 0.0),
            FabricKind::Metal => (0.3, 0.0, 1.0),
            FabricKind::ChainMail => (0.4, 0.0, 1.0),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Pattern {
    #[default]
    Solid,
    /// Horizontal stripes.
    Stripes,
    VerticalStripes,
    /// Gingham checks.
    Checks,
    Plaid,
    PolkaDots,
    /// The garment's `picture`, repeated.
    Picture,
}

/// Colour and material of a garment. `None` = the usual value for the kind.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Fabric {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub material: Option<FabricKind>,
    /// Main colour. For modelled garments with a texture, a tint (white keeps the texture as it is).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<Rgb>,
    pub pattern: Pattern,
    /// Second colour of the pattern.
    pub pattern_color: Rgb,
    /// Size of one pattern repeat, cm.
    pub pattern_scale_cm: f32,
    /// A picture to repeat when `pattern` is `picture` (embedded PNG, `data:image/png;base64,...`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub roughness: Option<f32>,
    /// Soft fabric glow at grazing angles.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sheen: Option<f32>,
}

impl Default for Fabric {
    fn default() -> Self {
        Fabric { material: None, color: None, pattern: Pattern::Solid, pattern_color: Rgb::new(0x22, 0x22, 0x22), pattern_scale_cm: 6.0, picture: None, roughness: None, sheen: None }
    }
}

/// [`Fabric`] with every value filled in.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FabricValues {
    pub material: FabricKind,
    pub color: Rgb,
    pub pattern: Pattern,
    pub pattern_color: Rgb,
    pub pattern_scale_cm: f32,
    pub picture: Option<String>,
    pub roughness: f32,
    pub sheen: f32,
    pub metalness: f32,
}

impl Fabric {
    pub fn default_material(kind: GarmentKind) -> FabricKind {
        use GarmentKind::*;
        match kind {
            Trousers | Shorts => FabricKind::Denim,
            Sweater | Beanie | Socks | Leggings | Bodysuit | Swimsuit => FabricKind::Knit,
            Coat => FabricKind::Wool,
            Jacket | Shoes | Boots | Gloves => FabricKind::Leather,
            _ => FabricKind::Cotton,
        }
    }

    pub fn default_color(kind: GarmentKind) -> Rgb {
        use GarmentKind::*;
        match kind {
            TShirt | Shirt | TankTop | Briefs | Bra | Socks => Rgb::new(0xEE, 0xEE, 0xEA),
            Sweater => Rgb::new(0x6B, 0x5B, 0x4E),
            Hoodie => Rgb::new(0x55, 0x5A, 0x62),
            Jacket | Shoes | Gloves => Rgb::new(0x2A, 0x24, 0x22),
            Boots => Rgb::new(0x4A, 0x33, 0x25),
            Coat => Rgb::new(0x5A, 0x4A, 0x3C),
            Robe => Rgb::new(0x4B, 0x3B, 0x6B),
            Trousers | Shorts => Rgb::new(0x2E, 0x4A, 0x6E),
            Leggings | Bodysuit => Rgb::new(0x1E, 0x1E, 0x22),
            Skirt => Rgb::new(0x33, 0x33, 0x3A),
            Dress => Rgb::new(0x8E, 0x2B, 0x3A),
            Swimsuit => Rgb::new(0x1F, 0x5F, 0x8B),
            Boxers => Rgb::new(0x3C, 0x50, 0x78),
            Beanie => Rgb::new(0x8B, 0x2E, 0x2E),
            Cap => Rgb::new(0x22, 0x3A, 0x5E),
            Asset => Rgb::new(0xFF, 0xFF, 0xFF),
        }
    }

    pub fn resolve(&self, kind: GarmentKind) -> FabricValues {
        let material = self.material.unwrap_or(Fabric::default_material(kind));
        let (r, s, m) = material.surface();
        FabricValues {
            material,
            color: self.color.unwrap_or(Fabric::default_color(kind)),
            pattern: self.pattern,
            pattern_color: self.pattern_color,
            pattern_scale_cm: self.pattern_scale_cm,
            picture: self.picture.clone(),
            roughness: self.roughness.unwrap_or(r),
            sheen: self.sheen.unwrap_or(s),
            metalness: m,
        }
    }
}

/// Is `id` a well-formed garment asset id (`builtin:<id>` or `user:<id>`)?
pub fn valid_asset_id(id: &str) -> bool {
    let Some((prefix, rest)) = id.split_once(':') else { return false };
    matches!(prefix, "builtin" | "user")
        && !rest.is_empty()
        && rest.len() <= 120
        && rest.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
        && !rest.contains("..")
}

/// Range checks for [`crate::spec::CharacterSpec::validate`].
pub fn check(c: &Clothing, p: &mut Vec<String>) {
    if c.garments.len() > MAX_GARMENTS {
        p.push(format!("clothing.garments: at most {MAX_GARMENTS} garments"));
    }
    for (i, g) in c.garments.iter().enumerate() {
        let path = format!("clothing.garments[{i}]");
        match (&g.kind, &g.asset) {
            (GarmentKind::Asset, None) => p.push(format!("{path}.asset is needed for a modelled garment")),
            (GarmentKind::Asset, Some(id)) if !valid_asset_id(id) => {
                p.push(format!("{path}.asset must look like \"builtin:<id>\" or \"user:<id>\""))
            }
            (k, Some(_)) if *k != GarmentKind::Asset => p.push(format!("{path}.asset is only for kind \"asset\"")),
            _ => {}
        }
        if g.name.chars().count() > 80 {
            p.push(format!("{path}.name is too long"));
        }
        for (name, v) in g.design.numbers() {
            let Some(v) = v else { continue };
            let (lo, hi) = match name {
                "thickness_mm" => (0.05, 200.0),
                "sole_cm" => (0.0, 40.0),
                _ => (-VALUE_LIMIT, VALUE_LIMIT),
            };
            if !v.is_finite() || v < lo || v > hi {
                p.push(format!("{path}.design.{name} must be between {lo} and {hi}"));
            }
        }
        let f = &g.fabric;
        if !(0.2..=1000.0).contains(&f.pattern_scale_cm) {
            p.push(format!("{path}.fabric.pattern_scale_cm must be between 0.2 and 1000"));
        }
        for (name, v) in [("roughness", f.roughness), ("sheen", f.sheen)] {
            if let Some(v) = v {
                if !v.is_finite() || !(0.0..=1.0).contains(&v) {
                    p.push(format!("{path}.fabric.{name} must be between 0 and 1"));
                }
            }
        }
        if let Some(pic) = &f.picture {
            if !pic.starts_with(crate::decals::DATA_URI_PREFIX) {
                p.push(format!("{path}.fabric.picture must be an embedded PNG (data URI)"));
            } else if pic.len() > crate::spec::MAX_EMBEDDED_IMAGE_CHARS {
                p.push(format!("{path}.fabric.picture is too large (pictures are limited to about 6 MB)"));
            }
        }
        if f.pattern == Pattern::Picture && f.picture.is_none() {
            p.push(format!("{path}.fabric.pattern \"picture\" needs a picture"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unset_values_take_the_kinds_defaults() {
        let g = Garment::designed(GarmentKind::Trousers);
        let d = g.design.resolve(g.kind);
        assert_eq!(d.length, 1.0);
        let mut g2 = g.clone();
        g2.design.length = Some(0.5);
        assert_eq!(g2.design.resolve(g2.kind).length, 0.5);
        assert_eq!(g.fabric.resolve(g.kind).material, FabricKind::Denim);
        assert_eq!(g.layer(), Layer::Base);
        assert_eq!(Garment::designed(GarmentKind::Socks).layer(), Layer::Underwear);
    }

    #[test]
    fn json_stays_small_and_round_trips() {
        let mut g = Garment::designed(GarmentKind::Skirt);
        g.design.flare = Some(0.8);
        let json = serde_json::to_string(&g).unwrap();
        assert!(json.contains("\"flare\":0.8") && !json.contains("sleeve_length"), "{json}");
        let back: Garment = serde_json::from_str(&json).unwrap();
        assert_eq!(back, g);
        let short: Garment = serde_json::from_str(r#"{"kind":"boots"}"#).unwrap();
        assert!(short.hide_body);
    }

    #[test]
    fn checks_catch_bad_values() {
        let mut c = Clothing::default();
        let mut g = Garment::designed(GarmentKind::Coat);
        g.design.thickness_mm = Some(-1.0);
        c.garments.push(g);
        c.garments.push(Garment { kind: GarmentKind::Asset, asset: Some("builtin:../x".into()), ..Garment::default() });
        c.garments.push(Garment { kind: GarmentKind::Asset, asset: None, ..Garment::default() });
        let mut p = Vec::new();
        check(&c, &mut p);
        assert_eq!(p.len(), 3, "{p:?}");
        assert!(valid_asset_id("builtin:male_casualsuit01") && valid_asset_id("user:my-coat_2"));
    }
}
