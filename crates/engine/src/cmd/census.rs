//! KHGIS's built-in Cambodian statistics: the General Population Census of Cambodia 2008 by
//! province, district, commune and village, and the Ministry of Environment's protected areas
//! (2018), as layers ready to map and analyse.

use serde_json::{Value, json};

use crate::{CmdResult, CommandSpec as C, Session};

pub fn commands() -> Vec<C> {
    vec![
        C::new("khgis.census", "Census 2008", "Home › Add › Cambodia Data", add_census).roles(&[]).effects(crate::policy::Effects::NONE).params(
            r##"{"level"?: "province" (default: 24 provinces)|"district" (193)|"commune" (1,621 communes and sangkats)|"village" (14,073 villages, as points), "field"?: a census field to map (default DENSITY, persons per km², for provinces, districts and communes; TOTPOP for villages), "province"?: a province's code (two digits, "07") or name, English or Khmer, to keep only its units (villages most of all), "lang"?: "km"|"en"} → adds the General Population Census of Cambodia 2008 (National Institute of Statistics) at that level, with every census field (households, population by sex and age, religion, marital status, literacy, education, disability, work, housing, lighting, cooking fuel, toilets and drinking water), field aliases saying what each holds, codes to join on (PROV_CODE, DIST_CODE, COMM_CODE, VILL_CODE), Khmer names (name_km) where the 2024 boundaries share the unit, and the field mapped: classes in colour for areas, sized circles for villages"##,
        ),
        C::new("khgis.protectedAreas", "Protected Areas (2018)", "Home › Add › Cambodia Data", add_protected).roles(&[]).effects(crate::policy::Effects::NONE).params(
            r##"{"lang"?: "km"|"en"} → adds Cambodia's 50 protected areas under the Ministry of Environment (2018): PA_Code, Name_E, PA_TYPE (National Park, Wildlife Sanctuary, Multiple Use Area, Protected Landscape, Natural Heritage Park, Ramsar), type_km and Decree_ha (the area the decree gives), coloured by type and labelled"##,
        ),
    ]
}

/// The census levels: (key, English layer name, Khmer layer name, the code field, the name field).
const LEVELS: [(&str, &str, &str, &str, &str); 4] = [
    ("province", "Census 2008 - Provinces", "ជំរឿនប្រជាជន ២០០៨ - ខេត្ត", "PROV_CODE", "PROV_NAME"),
    ("district", "Census 2008 - Districts", "ជំរឿនប្រជាជន ២០០៨ - ស្រុក", "DIST_CODE", "DIST_NAME"),
    ("commune", "Census 2008 - Communes", "ជំរឿនប្រជាជន ២០០៨ - ឃុំ", "COMM_CODE", "COMM_NAME"),
    ("village", "Census 2008 - Villages", "ជំរឿនប្រជាជន ២០០៨ - ភូមិ", "VILL_CODE", "VILL_NAME"),
];

/// What each census field holds: (field, English, Khmer where given). Counts of people unless they
/// say households; rates in per cent unless they say otherwise.
pub const FIELDS: &[(&str, &str, &str)] = &[
    ("PROV_CODE", "Province code", "លេខកូដខេត្ត"),
    ("DIST_CODE", "District code", "លេខកូដស្រុក"),
    ("COMM_CODE", "Commune code", "លេខកូដឃុំ"),
    ("VILL_CODE", "Village code", "លេខកូដភូមិ"),
    ("PROV_NAME", "Province", "ខេត្ត"),
    ("DIST_NAME", "District", "ស្រុក"),
    ("COMM_NAME", "Commune", "ឃុំ"),
    ("VILL_NAME", "Village", "ភូមិ"),
    ("name_km", "Name in Khmer", "ឈ្មោះជាភាសាខ្មែរ"),
    ("HH_TOT", "Households, all", "ចំនួនគ្រួសារសរុប"),
    ("HH_REG", "Regular households", "គ្រួសារធម្មតា"),
    ("TOTPOP", "Population", "ប្រជាជនសរុប"),
    ("MALES", "Males", "ប្រុស"),
    ("FEMALES", "Females", "ស្រី"),
    ("DENSITY", "Population density (persons per km²)", "ដង់ស៊ីតេប្រជាជន (នាក់/គ.ម²)"),
    ("URBAN", "Urban population (%)", "ប្រជាជនទីក្រុង (%)"),
    ("FHEADS", "Female-headed households (%)", "គ្រួសារមានស្ត្រីជាមេ (%)"),
    ("SEXRATIO", "Sex ratio (males per 100 females)", "សមាមាត្រភេទ (ប្រុសក្នុងស្រី ១០០)"),
    ("AVG_HS", "Average household size", "ទំហំគ្រួសារមធ្យម"),
    ("MALBL15", "Males under 15", "ប្រុសអាយុក្រោម ១៥"),
    ("MAL1019", "Males 10-19", ""),
    ("MAL1564", "Males 15-64", ""),
    ("MAL65OV", "Males 65 and over", ""),
    ("FEMBL15", "Females under 15", "ស្រីអាយុក្រោម ១៥"),
    ("FEM1019", "Females 10-19", ""),
    ("FEM1564", "Females 15-64", ""),
    ("FEM65OV", "Females 65 and over", ""),
    ("POPBL15", "Population under 15", "ប្រជាជនអាយុក្រោម ១៥"),
    ("POP1019", "Population 10-19", ""),
    ("POP1564", "Population 15-64", "ប្រជាជនអាយុ ១៥-៦៤"),
    ("POP65OV", "Population 65 and over", "ប្រជាជនអាយុ ៦៥ ឡើង"),
    ("FEM1549", "Women 15-49", ""),
    ("TOTMED", "Median age", "អាយុមធ្យម"),
    ("MALMED", "Median age, males", ""),
    ("FEMMED", "Median age, females", ""),
    ("DEPENDENCY", "Dependency ratio", "អត្រាពឹងផ្អែក"),
    ("CW_RATIO", "Child-woman ratio", ""),
    ("BUDDHIST", "Buddhists", "ពុទ្ធសាសនិក"),
    ("MUSLIM", "Muslims", "ឥស្លាមសាសនិក"),
    ("CHRISTIAN", "Christians", "គ្រិស្តសាសនិក"),
    ("OTH_REL", "Other religions", ""),
    ("SMAM_T", "Singulate mean age at marriage", ""),
    ("SMAM_M", "Singulate mean age at marriage, males", ""),
    ("SMAM_F", "Singulate mean age at marriage, females", ""),
    ("T_NEVMAR", "Never married (%)", ""),
    ("T_MARRIED", "Married (%)", ""),
    ("T_WIDOW", "Widowed (%)", ""),
    ("T_DIVSEP", "Divorced or separated (%)", ""),
    ("M_NEVMAR", "Males never married (%)", ""),
    ("M_MARRIED", "Males married (%)", ""),
    ("M_WIDOW", "Males widowed (%)", ""),
    ("M_DIVSEP", "Males divorced or separated (%)", ""),
    ("F_NEVMAR", "Females never married (%)", ""),
    ("F_MARRIED", "Females married (%)", ""),
    ("F_WIDOW", "Females widowed (%)", ""),
    ("F_DIVSEP", "Females divorced or separated (%)", ""),
    ("T_LIT15", "Literacy rate, 15 and over (%)", "អត្រាអក្ខរកម្ម អាយុ ១៥ ឡើង (%)"),
    ("M_LIT15", "Literacy rate, males 15 and over (%)", "អត្រាអក្ខរកម្មបុរស (%)"),
    ("F_LIT15", "Literacy rate, females 15 and over (%)", "អត្រាអក្ខរកម្មស្ត្រី (%)"),
    ("T_ATTEND", "School attendance (%)", "ការចូលរៀន (%)"),
    ("M_ATTEND", "School attendance, males (%)", ""),
    ("F_ATTEND", "School attendance, females (%)", ""),
    ("M_NOEDUC", "Males with no education", ""),
    ("M_PNC", "Males, primary not completed", ""),
    ("M_PRIM", "Males, primary completed", ""),
    ("M_LOWSEC", "Males, lower secondary", ""),
    ("M_SEC", "Males, secondary", ""),
    ("M_HIGH", "Males, beyond secondary", ""),
    ("F_NOEDUC", "Females with no education", ""),
    ("F_PNC", "Females, primary not completed", ""),
    ("F_PRIM", "Females, primary completed", ""),
    ("F_LOWSEC", "Females, lower secondary", ""),
    ("F_SEC", "Females, secondary", ""),
    ("F_HIGH", "Females, beyond secondary", ""),
    ("M25_NO", "Males 25 and over, no education", ""),
    ("M25_PNC", "Males 25 and over, primary not completed", ""),
    ("M25_PRIM", "Males 25 and over, primary", ""),
    ("M25_LS", "Males 25 and over, lower secondary", ""),
    ("M25_SEC", "Males 25 and over, secondary", ""),
    ("M25_HIGH", "Males 25 and over, beyond secondary", ""),
    ("F25_NO", "Females 25 and over, no education", ""),
    ("F25_PNC", "Females 25 and over, primary not completed", ""),
    ("F25_PRIM", "Females 25 and over, primary", ""),
    ("F25_LS", "Females 25 and over, lower secondary", ""),
    ("F25_SEC", "Females 25 and over, secondary", ""),
    ("F25_HIGH", "Females 25 and over, beyond secondary", ""),
    ("M_SEE", "Males with difficulty seeing", ""),
    ("M_SPEAK", "Males with difficulty speaking", ""),
    ("M_HEAR", "Males with difficulty hearing", ""),
    ("M_MOVE", "Males with difficulty moving", ""),
    ("M_MENTAL", "Males with a mental disability", ""),
    ("F_SEE", "Females with difficulty seeing", ""),
    ("F_SPEAK", "Females with difficulty speaking", ""),
    ("F_HEAR", "Females with difficulty hearing", ""),
    ("F_MOVE", "Females with difficulty moving", ""),
    ("F_MENTAL", "Females with a mental disability", ""),
    ("T_ACTIVE", "Economically active (%)", "សកម្មភាពសេដ្ឋកិច្ច (%)"),
    ("M_ACTIVE", "Economically active, males (%)", ""),
    ("F_ACTIVE", "Economically active, females (%)", ""),
    ("T_PRIMSEC", "Employed in the primary sector: farming, fishing, forestry (%)", "ការងារវិស័យកសិកម្ម (%)"),
    ("T_SECSEC", "Employed in the secondary sector: industry (%)", "ការងារវិស័យឧស្សាហកម្ម (%)"),
    ("T_TERSEC", "Employed in the tertiary sector: services (%)", "ការងារវិស័យសេវាកម្ម (%)"),
    ("M_PRIMSEC", "Males in the primary sector (%)", ""),
    ("M_SECSEC", "Males in the secondary sector (%)", ""),
    ("M_TERSEC", "Males in the tertiary sector (%)", ""),
    ("F_PRIMSEC", "Females in the primary sector (%)", ""),
    ("F_SECSEC", "Females in the secondary sector (%)", ""),
    ("F_TERSEC", "Females in the tertiary sector (%)", ""),
    ("T_UER", "Unemployment rate (%)", "អត្រាគ្មានការងារធ្វើ (%)"),
    ("M_UER", "Unemployment rate, males (%)", ""),
    ("F_UER", "Unemployment rate, females (%)", ""),
    ("D_OWN", "Households: dwelling owned", ""),
    ("D_RENT", "Households: dwelling rented", ""),
    ("D_FREE", "Households: dwelling rent-free", ""),
    ("D_OTH", "Households: dwelling held otherwise", ""),
    ("L_CITY", "Households lit by city power", "គ្រួសារប្រើភ្លើងរដ្ឋ"),
    ("L_GEN", "Households lit by a generator", ""),
    ("L_CG", "Households lit by city power and a generator", ""),
    ("L_KERO", "Households lit by kerosene", "គ្រួសារប្រើប្រេងកាត"),
    ("L_CAND", "Households lit by candles", ""),
    ("L_BATT", "Households lit by batteries", "គ្រួសារប្រើអាគុយ"),
    ("L_OTH", "Households lit otherwise", ""),
    ("F_FIRE", "Households cooking with firewood", "គ្រួសារដាំស្លដោយអុស"),
    ("F_CHAR", "Households cooking with charcoal", ""),
    ("F_KEROS", "Households cooking with kerosene", ""),
    ("F_LPG", "Households cooking with LPG", ""),
    ("F_ELEC", "Households cooking with electricity", ""),
    ("F_NONE", "Households that don't cook", ""),
    ("F_OTH", "Households cooking with other fuel", ""),
    ("T_NOT", "Households without a toilet", "គ្រួសារគ្មានបង្គន់"),
    ("T_SEW", "Households with a toilet to a sewer", ""),
    ("T_SEP", "Households with a toilet to a septic tank", ""),
    ("T_PIT", "Households with a pit latrine", ""),
    ("T_OTH", "Households with another toilet", ""),
    ("W_PIPED", "Households drinking piped water", "គ្រួសារប្រើទឹកម៉ាស៊ីន"),
    ("W_TUBED", "Households drinking from a tube or piped well", ""),
    ("W_PROTECT", "Households drinking from a protected dug well", ""),
    ("W_UNPROT", "Households drinking from an unprotected dug well", ""),
    ("W_RAIN", "Households drinking rainwater", ""),
    ("W_SPRING", "Households drinking from springs, rivers, streams or ponds", ""),
    ("W_BOUGHT", "Households drinking bought water", ""),
    ("W_OTHER", "Households drinking other water", ""),
    ("WL_WITHIN", "Households with water within the premises", ""),
    ("WL_NEAR", "Households with water near the premises", ""),
    ("WL_AWAY", "Households with water away from the premises", ""),
    ("AREA", "Area (km²)", "ផ្ទៃក្រឡា (គ.ម²)"),
    ("NOTE", "Note", "កំណត់សម្គាល់"),
];

/// The census, unpacked and read once: its province, district and commune collections.
fn polygons() -> Result<&'static Value, String> {
    static V: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
    if let Some(v) = V.get() {
        return Ok(v);
    }
    let text = crate::sample::cambodia_census();
    if text.is_empty() {
        return Err(rustgis_data::bundled::not_ready(rustgis_data::bundled::Bundle::CambodiaCensus)
            .unwrap_or_else(|| "the built-in census couldn't be unpacked".into()));
    }
    let v: Value = serde_json::from_str(text).map_err(|e| format!("the built-in census: {e}"))?;
    Ok(V.get_or_init(|| v))
}

/// The province a `province` parameter names: its two-digit code, from the code itself or an
/// English or Khmer name (of 2008 or the bundled 2024 boundaries).
fn province_code(p: &str) -> Result<String, String> {
    let p = p.trim();
    if p.len() == 2 && p.chars().all(|c| c.is_ascii_digit()) {
        return Ok(p.to_string());
    }
    let squash = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    let want = squash(p);
    let adm1: Value = serde_json::from_str(crate::sample::CAMBODIA_PROVINCES).unwrap_or(Value::Null);
    let mut named = Vec::new();
    for f in adm1.get("features").and_then(Value::as_array).into_iter().flatten() {
        let props = &f["properties"];
        named.push((props["code"].as_str().unwrap_or(""), props["name"].as_str().unwrap_or(""), props["name_km"].as_str().unwrap_or("")));
    }
    if let Ok(census) = polygons() {
        for f in census["province"]["features"].as_array().into_iter().flatten() {
            let props = &f["properties"];
            named.push((props["PROV_CODE"].as_str().unwrap_or(""), props["PROV_NAME"].as_str().unwrap_or(""), ""));
        }
    }
    named
        .iter()
        .find(|(_, en, km)| squash(en) == want || (!km.is_empty() && squash(km) == want))
        .map(|(code, _, _)| code.to_string())
        .ok_or_else(|| format!("no province '{p}' (a two-digit code such as \"07\", or its name)"))
}

/// `khgis.census`: a census level as a layer, its field mapped.
fn add_census(s: &mut Session, p: &Value) -> CmdResult {
    let khmer = p.get("lang").and_then(Value::as_str) == Some("km");
    let level = p.get("level").and_then(Value::as_str).unwrap_or("province");
    let (_, en, km, code_field, name_field) =
        LEVELS.iter().find(|l| l.0 == level).copied().ok_or("level is province, district, commune or village")?;
    let village = level == "village";
    let province = p.get("province").and_then(Value::as_str).filter(|v| !v.trim().is_empty()).map(province_code).transpose()?;
    let mut fc = if village {
        let text = crate::sample::cambodia_villages();
        if text.is_empty() {
            return Err(rustgis_data::bundled::not_ready(rustgis_data::bundled::Bundle::CambodiaVillages)
                .unwrap_or_else(|| "the built-in villages couldn't be unpacked".into()));
        }
        serde_json::from_str::<Value>(text).map_err(|e| format!("the built-in villages: {e}"))?
    } else {
        polygons()?[level].clone()
    };
    let mut name = if khmer { km.to_string() } else { en.to_string() };
    if let Some(code) = &province {
        if let Some(fs) = fc.get_mut("features").and_then(Value::as_array_mut) {
            fs.retain(|f| f["properties"][code_field].as_str().is_some_and(|c| c.starts_with(code.as_str())));
            if fs.is_empty() {
                return Err(format!("the census has no {level} in province {code}"));
            }
        }
        let label = census_province_name(code, khmer).unwrap_or_else(|| code.clone());
        name = format!("{name} ({label})");
    }
    let field = p.get("field").and_then(Value::as_str).unwrap_or(if village { "TOTPOP" } else { "DENSITY" }).to_string();
    if !FIELDS.iter().any(|(f, _, _)| *f == field)
        || matches!(field.as_str(), "NOTE" | "name_km")
        || field.ends_with("_CODE")
        || field.ends_with("_NAME")
    {
        return Err(format!("'{field}' is not a census number (TOTPOP, DENSITY, T_LIT15, HH_TOT…)"));
    }
    let added = s.map().layer_by_name(&name).is_none();
    if added {
        let text = serde_json::to_string(&fc).map_err(|e| e.to_string())?;
        s.run("layer.addDataText", &json!({"fileName": format!("census_2008_{level}.geojson"), "text": text, "name": name}))?;
    }
    let id = s.map().layer_by_name(&name).map(|l| l.id).ok_or("the census layer wasn't added")?;
    if let Some(l) = s.map_mut().layer_mut(id) {
        for f in &mut l.dataset.fields {
            if let Some((_, e, k)) = FIELDS.iter().find(|(n, _, _)| *n == f.name) {
                f.alias = Some(if khmer && !k.is_empty() { (*k).to_string() } else { (*e).to_string() });
            }
        }
    }
    if l_has_field(s, id, &field) {
        if village {
            s.run("layer.symbology", &json!({"layer": id, "type": "proportional", "field": field}))?;
        } else {
            s.run(
                "layer.symbology",
                &json!({"layer": id, "type": "graduated", "field": field, "classes": 5, "method": "naturalbreaks", "ramp": "Magma"}),
            )?;
            s.run("layer.invertRamp", &json!({"layer": id}))?;
        }
    }
    let label = if khmer && !village { "name_km" } else { name_field };
    s.run("labels.field", &json!({"layer": id, "field": label}))?;
    s.run("labels.enable", &json!({"layer": id, "on": level == "province" || province.is_some() && level != "village"}))?;
    let n = s.map().layer(id).map_or(0, |l| l.dataset.features.len());
    Ok(json!({"layer": name, "added": added, "features": n, "field": field, "code": code_field,
        "source": "General Population Census of Cambodia 2008, National Institute of Statistics, Ministry of Planning"}))
}

fn l_has_field(s: &Session, id: u32, field: &str) -> bool {
    s.map().layer(id).is_some_and(|l| l.dataset.field_index(field).is_some())
}

/// A province's name in the census (English) or the 2024 boundaries (Khmer).
fn census_province_name(code: &str, khmer: bool) -> Option<String> {
    let adm1: Value = serde_json::from_str(crate::sample::CAMBODIA_PROVINCES).ok()?;
    adm1["features"]
        .as_array()?
        .iter()
        .find(|f| f["properties"]["code"].as_str() == Some(code))
        .and_then(|f| f["properties"][if khmer { "name_km" } else { "name" }].as_str())
        .map(str::to_string)
}

/// The protected areas' types and their colours.
const PA_COLOURS: [(&str, &str); 6] = [
    ("National Park", "#2E8B57"),
    ("Wildlife Sanctuary", "#7BB661"),
    ("Multiple Use Area", "#C9A227"),
    ("Protected Landscape", "#8FBC8F"),
    ("Natural Heritage Park", "#B5651D"),
    ("Ramsar", "#3A8FC9"),
];

/// `khgis.protectedAreas`: the Ministry of Environment's protected areas (2018).
fn add_protected(s: &mut Session, p: &Value) -> CmdResult {
    let khmer = p.get("lang").and_then(Value::as_str) == Some("km");
    let name = if khmer { "តំបន់ការពារធម្មជាតិ ២០១៨" } else { "Protected Areas 2018" };
    let added = s.map().layer_by_name(name).is_none();
    if added {
        let text = crate::sample::cambodia_protected_areas();
        if text.is_empty() {
            return Err("the built-in protected areas couldn't be unpacked".into());
        }
        s.run("layer.addDataText", &json!({"fileName": "protected_areas_2018.geojson", "text": text, "name": name}))?;
    }
    let id = s.map().layer_by_name(name).map(|l| l.id).ok_or("the protected areas weren't added")?;
    if let Some(l) = s.map_mut().layer_mut(id) {
        for f in &mut l.dataset.fields {
            f.alias = match f.name.as_str() {
                "PA_Code" => Some(if khmer { "លេខកូដ" } else { "Code" }.into()),
                "Name_E" => Some(if khmer { "ឈ្មោះ" } else { "Name" }.into()),
                "PA_TYPE" => Some("Type".into()),
                "type_km" => Some("ប្រភេទ".into()),
                "Decree_ha" => Some(
                    if khmer {
                        "ផ្ទៃក្រឡាតាមអនុក្រឹត្យ (ហិកតា)"
                    } else {
                        "Area by decree (ha)"
                    }
                    .into(),
                ),
                _ => f.alias.take(),
            };
        }
    }
    let by = if khmer { "type_km" } else { "PA_TYPE" };
    s.run("layer.symbology", &json!({"layer": id, "type": "unique", "field": by}))?;
    for (ty, colour) in PA_COLOURS {
        let value = if khmer { pa_type_km(ty) } else { ty };
        let _ = s.run("layer.classStyle", &json!({"layer": id, "value": value, "color": colour, "outline": "#1F4D2B"}));
    }
    s.run("layer.transparency", &json!({"layer": id, "value": 20}))?;
    s.run("labels.field", &json!({"layer": id, "field": "Name_E"}))?;
    s.run("labels.enable", &json!({"layer": id, "on": true}))?;
    let n = s.map().layer(id).map_or(0, |l| l.dataset.features.len());
    Ok(json!({"layer": name, "added": added, "features": n, "source": "Protected areas of Cambodia, Ministry of Environment (2018)"}))
}

/// A protected area type in Khmer, as the bundled data's type_km has it.
fn pa_type_km(ty: &str) -> &'static str {
    match ty {
        "National Park" => "ឧទ្យានជាតិ",
        "Wildlife Sanctuary" => "ដែនជម្រកសត្វព្រៃ",
        "Multiple Use Area" => "តំបន់ប្រើប្រាស់ច្រើនយ៉ាង",
        "Protected Landscape" => "តំបន់ទេសភាពការពារ",
        "Natural Heritage Park" => "ឧទ្យានបេតិកភណ្ឌធម្មជាតិ",
        _ => "តំបន់ដីសើមរ៉ាមសារ",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_census_level_comes_with_its_fields_named_and_mapped() {
        let mut s = Session::new(crate::Project::default());
        for (level, n) in [("province", 24), ("district", 193), ("commune", 1621)] {
            let r = s.run("khgis.census", &json!({"level": level})).unwrap();
            assert_eq!(r["features"], n, "{level}");
            let l = s.map().layer_by_name(r["layer"].as_str().unwrap()).unwrap();
            assert!(matches!(l.renderer, rustgis_map::Renderer::Graduated { .. }), "{level}");
            let d = l.dataset.field_index("DENSITY").unwrap();
            assert_eq!(l.dataset.fields[d].display(), "Population density (persons per km²)");
            assert!(l.dataset.field_index("TOTPOP").is_some() && l.dataset.field_index("name_km").is_some());
        }
        // Every field the census has is described.
        let census = polygons().unwrap();
        for level in ["province", "district", "commune"] {
            for k in census[level]["features"][0]["properties"].as_object().unwrap().keys() {
                assert!(FIELDS.iter().any(|(f, _, _)| f == k), "{level} {k} is described");
            }
        }
        // Phnom Penh's 2008 population, as the census published it.
        let pp = census["province"]["features"].as_array().unwrap().iter().find(|f| f["properties"]["PROV_CODE"] == "12").unwrap();
        assert_eq!(pp["properties"]["TOTPOP"], 1_327_615);
        assert_eq!(pp["properties"]["name_km"], "ភ្នំពេញ");
        // Kampot's villages, by name in Khmer.
        let r = s.run("khgis.census", &json!({"level": "village", "province": "កំពត", "lang": "km"})).unwrap();
        let n = r["features"].as_u64().unwrap();
        assert!((400..1000).contains(&n), "{n}");
        let l = s.map().layer_by_name(r["layer"].as_str().unwrap()).unwrap();
        assert!(matches!(l.renderer, rustgis_map::Renderer::Proportional { .. }));
        let k = l.dataset.field_index("PROV_CODE").unwrap();
        assert!((0..l.dataset.features.len()).all(|r| l.dataset.value(r, k).to_string() == "07"));
        assert!(s.run("khgis.census", &json!({"level": "village", "province": "Atlantis"})).is_err());
        assert!(s.run("khgis.census", &json!({"field": "COMM_NAME"})).is_err());
        // The same level again is restyled, not added twice.
        let r = s.run("khgis.census", &json!({"level": "province", "field": "T_LIT15"})).unwrap();
        assert_eq!(r["added"], false);
    }

    #[test]
    fn protected_areas_come_coloured_by_type() {
        let mut s = Session::new(crate::Project::default());
        let r = s.run("khgis.protectedAreas", &json!({})).unwrap();
        assert_eq!(r["features"], 50);
        let l = s.map().layer_by_name("Protected Areas 2018").unwrap();
        let t = l.dataset.field_index("PA_TYPE").unwrap();
        let types: std::collections::BTreeSet<String> = (0..l.dataset.features.len()).map(|r| l.dataset.value(r, t).to_string()).collect();
        assert_eq!(types.len(), 6, "{types:?}");
        assert!(types.iter().all(|t| PA_COLOURS.iter().any(|(n, _)| n == t)), "{types:?}");
        assert!(matches!(l.renderer, rustgis_map::Renderer::Unique { .. }));
        s.run("khgis.protectedAreas", &json!({"lang": "km"})).unwrap();
        assert!(s.map().layer_by_name("តំបន់ការពារធម្មជាតិ ២០១៨").is_some());
    }
}
