//! Basemaps of the other celestial bodies (#223): Web Mercator raster tiles of the Moon, Mars,
//! Mercury, Venus, the Galilean moons, Titan, Pluto and Charon, from OpenPlanetaryMap and USGS
//! Astrogeology. The body switcher puts one under a map when it moves the map to its body.
//!
//! Where they come from:
//! - OpenPlanetaryMap's CARTO composites send CORS headers and are read directly.
//! - OpenPlanetaryMap's single-layer mosaics sit in S3 buckets that send no CORS headers, which the
//!   browser build can't read, so they go through the opengeos tile service (`tiles.geolibre.app`,
//!   shared with GeoLibre), which adds them and caches the tiles at the edge. They are TMS.
//! - USGS Astrogeology serves the other bodies as WMS in equirectangular lon/lat only. KHGIS asks
//!   its MapServer for each map tile's area in longitude and latitude and warps the picture into
//!   place itself, as it draws any WMS layer offered in another system (`rustgis_data::ogc::warp`).
//!   The server sends CORS headers, so the browser build reads it directly too. (The opengeos tile
//!   service once warped these, but USGS now refuses it, and every tile answered 404.)

/// A planetary basemap: XYZ (or TMS) raster tiles of one body.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlanetBasemap {
    /// Its id, the tile layer's catalog id.
    pub id: &'static str,
    /// The [`rustgis_geom::Body`] it shows.
    pub body: &'static str,
    pub name: &'static str,
    /// The tile address, or for a USGS WMS layer its GetMap address, which [`Self::address`]
    /// makes a warped one.
    pub url: &'static str,
    /// A USGS WMS layer in longitude and latitude, warped to Web Mercator tiles.
    pub wms: bool,
    /// Rows counted from the south.
    pub tms: bool,
    /// The deepest zoom the source has (deeper ones are drawn from it).
    pub max_zoom: u8,
    pub attribution: &'static str,
}

/// Imagery selected when the celestial body switcher returns to the Earth. Kept separate
/// from the planetary catalog so `basemap: false` continues to preserve Earth web basemaps.
pub const EARTH_BASEMAP: PlanetBasemap = PlanetBasemap {
    id: "usgs-imagery",
    body: "earth",
    name: "USGS Imagery",
    url: "https://basemap.nationalmap.gov/arcgis/rest/services/USGSImageryOnly/MapServer/tile/{z}/{y}/{x}",
    wms: false,
    tms: false,
    max_zoom: 16,
    attribution: "USGS The National Map",
};

/// An OpenPlanetaryMap mosaic the opengeos tile service passes through with CORS headers, `$id`
/// its dataset there. They are TMS.
macro_rules! served {
    ($id:literal, $body:literal, $name:literal, $max:literal, $attr:literal) => {
        PlanetBasemap {
            id: concat!("planet-", $id),
            body: $body,
            name: $name,
            url: concat!("https://tiles.geolibre.app/opm/", $id, "/{z}/{x}/{y}.png"),
            wms: false,
            tms: true,
            max_zoom: $max,
            attribution: $attr,
        }
    };
}

/// The USGS Astrogeology MapServer, which draws every body's layers in longitude and latitude.
pub const USGS_MAPSERVER: &str = "https://planetarymaps.usgs.gov/cgi-bin/mapserv";

/// A USGS Astrogeology WMS layer: `$map` its MapServer map file, `$layer` its WMS layer name.
macro_rules! usgs {
    ($id:literal, $body:literal, $name:literal, $map:literal, $layer:literal, $max:literal, $attr:literal) => {
        PlanetBasemap {
            id: concat!("planet-", $id),
            body: $body,
            name: $name,
            url: concat!(
                "https://planetarymaps.usgs.gov/cgi-bin/mapserv?map=",
                $map,
                "&SERVICE=WMS&VERSION=1.1.1&REQUEST=GetMap&LAYERS=",
                $layer,
                "&STYLES=&SRS={ncrs}&BBOX={nbbox}&WIDTH={nw}&HEIGHT={nh}&FORMAT=image/png&TRANSPARENT=TRUE"
            ),
            wms: true,
            tms: false,
            max_zoom: $max,
            attribution: $attr,
        }
    };
}

/// Every planetary basemap, grouped by body; a body's first is the one the switcher picks.
pub const BASEMAPS: [PlanetBasemap; 21] = [
    // The Moon.
    served!("moon-hillshaded-albedo", "moon", "Hillshaded Albedo", 6, "NASA / LOLA / USGS · OpenPlanetaryMap"),
    PlanetBasemap {
        id: "planet-moon-basemap-v0-1",
        body: "moon",
        name: "OpenPlanetaryMap Basemap",
        url: "https://cartocdn-gusc.global.ssl.fastly.net/opmbuilder/api/v1/map/named/opm-moon-basemap-v0-1/all/{z}/{x}/{y}.png",
        wms: false,
        tms: false,
        max_zoom: 6,
        attribution: "OpenPlanetaryMap",
    },
    // Mars.
    served!("mars-viking-mdim21", "mars", "Viking MDIM2.1", 7, "NASA / Viking / USGS · OpenPlanetaryMap"),
    PlanetBasemap {
        id: "planet-mars-basemap-v0-2",
        body: "mars",
        name: "OpenPlanetaryMap Basemap",
        url: "https://cartocdn-gusc.global.ssl.fastly.net/opmbuilder/api/v1/map/named/opm-mars-basemap-v0-2/all/{z}/{x}/{y}.png",
        wms: false,
        tms: false,
        max_zoom: 6,
        attribution: "OpenPlanetaryMap",
    },
    served!("mars-mola-color-noshade", "mars", "MOLA Colour Elevation", 6, "NASA / MOLA · OpenPlanetaryMap"),
    served!("mars-mola-color", "mars", "MOLA Shaded Colour Elevation", 6, "NASA / MOLA · OpenPlanetaryMap"),
    served!("mars-mola-gray", "mars", "MOLA Shaded Grey Elevation", 9, "NASA / MOLA · OpenPlanetaryMap"),
    served!("mars-hillshade", "mars", "Hillshade", 6, "NASA / MOLA · OpenPlanetaryMap"),
    // The other bodies, by name.
    usgs!(
        "callisto-galileo-voyager",
        "callisto",
        "Galileo / Voyager",
        "/maps/jupiter/callisto_simp_cyl.map",
        "GALILEO_VOYAGER",
        6,
        "NASA / JPL · USGS Astrogeology"
    ),
    usgs!(
        "charon-mosaic",
        "charon",
        "New Horizons Mosaic",
        "/maps/pluto/charon_simp_cyl.map",
        "NEWHORIZONS_CHARON_MOSAIC",
        6,
        "NASA / JHU APL / SwRI · USGS Astrogeology"
    ),
    usgs!(
        "europa-galileo-voyager",
        "europa",
        "Galileo / Voyager",
        "/maps/jupiter/europa_simp_cyl.map",
        "GALILEO_VOYAGER",
        6,
        "NASA / JPL · USGS Astrogeology"
    ),
    usgs!(
        "ganymede-galileo-voyager",
        "ganymede",
        "Galileo / Voyager",
        "/maps/jupiter/ganymede_simp_cyl.map",
        "GALILEO_VOYAGER",
        6,
        "NASA / JPL · USGS Astrogeology"
    ),
    usgs!(
        "io-galileo-color",
        "io",
        "Galileo SSI Colour",
        "/maps/jupiter/io_simp_cyl.map",
        "SSI_color",
        6,
        "NASA / JPL · USGS Astrogeology"
    ),
    usgs!(
        "mercury-messenger-color",
        "mercury",
        "MESSENGER Colour Mosaic",
        "/maps/mercury/mercury_simp_cyl.map",
        "MESSENGER_Color",
        7,
        "NASA / JHU APL / CIW · USGS Astrogeology"
    ),
    usgs!(
        "mercury-messenger",
        "mercury",
        "MESSENGER Basemap",
        "/maps/mercury/mercury_simp_cyl.map",
        "MESSENGER",
        7,
        "NASA / JHU APL · USGS Astrogeology"
    ),
    usgs!(
        "pluto-mosaic",
        "pluto",
        "New Horizons Mosaic",
        "/maps/pluto/pluto_simp_cyl.map",
        "NEWHORIZONS_PLUTO_MOSAIC",
        7,
        "NASA / JHU APL / SwRI · USGS Astrogeology"
    ),
    usgs!(
        "pluto-color",
        "pluto",
        "New Horizons Colour Shaded Relief",
        "/maps/pluto/pluto_simp_cyl.map",
        "NEWHORIZONS_PLUTO_ClrSHADE",
        7,
        "NASA / JHU APL / SwRI · USGS Astrogeology"
    ),
    usgs!(
        "titan-cassini",
        "titan",
        "Cassini ISS Mosaic",
        "/maps/saturn/titan_simp_cyl.map",
        "Titan_ISS_Controlled_Mosaic",
        6,
        "NASA / JPL / SSI · USGS Astrogeology"
    ),
    usgs!(
        "titan-hisar",
        "titan",
        "Cassini HiSAR Mosaic",
        "/maps/saturn/titan_simp_cyl.map",
        "Titan_HiSAR_Mosaic",
        6,
        "NASA / JPL / USGS · USGS Astrogeology"
    ),
    usgs!(
        "venus-magellan-color",
        "venus",
        "Magellan C3-MDIR Colour",
        "/maps/venus/venus_simp_cyl.map",
        "MAGELLAN_color",
        6,
        "NASA / JPL · USGS Astrogeology"
    ),
    usgs!(
        "venus-magellan",
        "venus",
        "Magellan Radar (FMAP)",
        "/maps/venus/venus_simp_cyl.map",
        "MAGELLAN",
        6,
        "NASA / JPL · USGS Astrogeology"
    ),
];

impl PlanetBasemap {
    /// The address a tile layer of it takes: its tile address, or for a USGS WMS layer its GetMap
    /// address asked in longitude and latitude (EPSG:4326, west first, as WMS 1.1.1 writes it)
    /// for each map tile's area and warped into place.
    pub fn address(&self) -> String {
        if !self.wms {
            return self.url.to_string();
        }
        let warp = rustgis_data::ogc::warp::Warp {
            epsg: 4326,
            grid: rustgis_data::ogc::warp::Grid::Map { lat_first: false },
            area: Some([-180.0, -90.0, 180.0, 90.0]),
            systems: Vec::new(),
        };
        warp.address(self.url)
    }
}

/// The address a planetary basemap tile layer should have, when a project saved it at one that
/// no longer answers: the opengeos tile service's warped USGS layers (`…/wms/<id>/…`), which USGS
/// now refuses.
pub fn moved_address(id: &str, url: &str) -> Option<String> {
    let b = basemap(id).filter(|b| b.wms)?;
    let name = b.id.strip_prefix("planet-")?;
    (url.starts_with("https://tiles.geolibre.app/wms/") && url.contains(&format!("/wms/{name}/"))).then(|| b.address())
}

/// A body's basemaps (none for the Earth, whose are the ordinary ones).
pub fn basemaps_of(body: &str) -> impl Iterator<Item = &'static PlanetBasemap> + '_ {
    BASEMAPS.iter().filter(move |b| b.body == body)
}

/// The planetary basemap with this id (with or without its `planet-` prefix).
pub fn basemap(id: &str) -> Option<&'static PlanetBasemap> {
    let id = id.trim();
    BASEMAPS.iter().find(|b| b.id == id || b.id.strip_prefix("planet-") == Some(id))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SERVICE: &str = "https://tiles.geolibre.app/";

    #[test]
    fn every_body_but_the_earth_has_basemaps() {
        for body in rustgis_geom::BODIES {
            assert_eq!(basemaps_of(body.id).next().is_some(), !body.is_earth(), "{}", body.id);
        }
        for (i, b) in BASEMAPS.iter().enumerate() {
            assert!(rustgis_geom::Body::find(b.body).is_some(), "{}", b.id);
            assert!(b.address().starts_with("https://") && b.address().contains("{z}/{x}/{y}"), "{}", b.url);
            assert!(BASEMAPS.iter().skip(i + 1).all(|o| o.id != b.id), "{}", b.id);
            // The mosaics passed through are TMS; the warped WMS layers and CARTO's are XYZ.
            assert_eq!(b.url.starts_with(&format!("{SERVICE}opm/")), b.tms, "{}", b.id);
            // No layer goes through the tile service's USGS warping, which USGS refuses.
            assert!(!b.url.contains("/wms/"), "{}", b.id);
            assert_eq!(b.wms, b.url.starts_with(USGS_MAPSERVER), "{}", b.id);
        }
        assert_eq!(basemap("mars-hillshade").map(|b| b.body), Some("mars"));
        assert_eq!(basemaps_of("moon").next().map(|b| b.id), Some("planet-moon-hillshaded-albedo"));
        assert!(basemap("planet-titan-cassini").is_some() && basemap("usgs-imagery").is_none());
    }

    /// The other bodies come straight from USGS, asked in longitude and latitude for each tile.
    #[test]
    fn usgs_layers_are_warped_from_longitude_and_latitude() {
        use rustgis_data::ogc::warp::{Grid, Warp};
        let venus = basemap("venus-magellan-color").unwrap();
        let address = venus.address();
        let filled = address.replace("{z}/{x}/{y}", "2/1/1");
        let (base, zxy, w) = Warp::parse(&filled).unwrap();
        assert_eq!((zxy, w.epsg, w.grid), ((2, 1, 1), 4326, Grid::Map { lat_first: false }));
        assert!(base.starts_with("https://planetarymaps.usgs.gov/cgi-bin/mapserv?map=/maps/venus/venus_simp_cyl.map&"), "{base}");
        assert!(base.contains("&LAYERS=MAGELLAN_color&") && base.contains("VERSION=1.1.1"), "{base}");
        for p in ["{ncrs}", "{nbbox}", "{nw}", "{nh}"] {
            assert!(base.contains(p), "{p} in {base}");
        }
        // Mars and the Moon are tiles as they come.
        let mars = basemap("mars-hillshade").unwrap();
        assert_eq!(mars.address(), mars.url);
        // A project saved with the old address gets the new one; others are left alone.
        let old = "https://tiles.geolibre.app/wms/venus-magellan-color/{z}/{x}/{y}.png";
        assert_eq!(moved_address("planet-venus-magellan-color", old), Some(address));
        assert_eq!(moved_address("planet-mars-hillshade", mars.url), None);
        assert_eq!(moved_address("planet-titan-cassini", old), None);
        assert_eq!(moved_address("osm", old), None);
    }
}
