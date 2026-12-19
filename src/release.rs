//! Release codenames: each minor version is named after a Japanese city, taken
//! in ascending order of population, so later releases get bigger cities. The
//! name advances with the minor version, and patch releases share their minor's.
//! The order is Cherry's and continues from it: 2.4 Wakkanai, 3.0 Chitose.

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// When this build was made.
pub const BUILD_DATE: &str = env!("SAKURA_BUILD_DATE");

const CITIES: [&str; 38] = [
    "Utashinai",   // 2,989
    "Yūbari",      // 7,334
    "Mikasa",      // 8,040
    "Akabira",     // 9,698
    "Ashibetsu",   // 12,555
    "Sunagawa",    // 16,486
    "Shibetsu",    // 17,858
    "Fukagawa",    // 20,039
    "Rumoi",       // 20,114
    "Bibai",       // 20,413
    "Furano",      // 21,131
    "Mombetsu",    // 21,215
    "Nemuro",      // 24,636
    "Nayoro",      // 27,282
    "Wakkanai",    // 33,563
    "Abashiri",    // 35,759
    "Takikawa",    // 39,490
    "Hokuto",      // 44,302
    "Noboribetsu", // 46,391
    "Muroran",     // 82,383
    "Chitose",     // 97,950
    "Otaru",       // 111,299
    "Kitami",      // 115,480
    "Ebetsu",      // 121,056
    "Kushiro",     // 165,077
    "Obihiro",     // 166,536
    "Hirosaki",    // 168,466
    "Tomakomai",   // 170,113
    "Hachinohe",   // 223,415
    "Hakodate",    // 251,084
    "Aomori",      // 275,192
    "Morioka",     // 289,731
    "Akita",       // ~305,000
    "Naha",        // ~317,000
    "Asahikawa",   // 329,306
    "Miyazaki",    // ~401,000
    "Nagasaki",    // ~409,000
    "Ōita",        // ~477,000
];

/// A photo of a codename's city, drawn as dots at the top of About.
pub struct Photo {
    slug: &'static str,
    /// Where the wash is centred vertically, 0 at the top: the skyline rather
    /// than an empty sky.
    pub focus_y: f32,
    pub author: &'static str,
    pub license: &'static str,
    pub source: &'static str,
}

/// One per codename from 3.0 on, all from Wikimedia Commons.
const PHOTOS: [Photo; 18] = [
    Photo {
        slug: "chitose",
        focus_y: 0.55,
        author: "MIKI Yoshihito from Sapporo City,Hokkaido., JAPAN",
        license: "CC BY 2.0",
        source: "https://commons.wikimedia.org/wiki/File:New_Chitose_Airport_Terminal_from_the_airplane%3B_July_2018.jpg",
    },
    Photo {
        slug: "otaru",
        focus_y: 0.55,
        author: "othree",
        license: "CC BY 2.0",
        source: "https://commons.wikimedia.org/wiki/File:Sakura_town_around_rotary_intersection,_Otaru_city,_Hokkaido(7982383476).jpg",
    },
    Photo {
        slug: "kitami",
        focus_y: 0.55,
        author: "Yasu",
        license: "CC BY-SA 3.0",
        source: "https://commons.wikimedia.org/wiki/File:Tokachi-Okhotsk_Expressway_Kitami-chuo_Interchange.jpg",
    },
    Photo {
        slug: "ebetsu",
        focus_y: 0.62,
        author: "Yobito KAYANUMA",
        license: "CC BY-SA 3.0",
        source: "https://commons.wikimedia.org/wiki/File:%E8%B1%8A%E5%B9%8C_-_panoramio.jpg",
    },
    Photo {
        slug: "kushiro",
        focus_y: 0.55,
        author: "らんぼんたいち",
        license: "CC BY-SA 3.0",
        source: "https://commons.wikimedia.org/wiki/File:%E3%81%AC%E3%81%95%E3%81%BE%E3%81%84%E5%85%AC%E5%9C%92%E3%81%8B%E3%82%89%E3%81%AE%E9%81%A0%E6%99%AF_2014-06-02_22-26.jpg",
    },
    Photo { slug: "obihiro", focus_y: 0.55, author: "melvil", license: "CC BY-SA 4.0", source: "https://commons.wikimedia.org/wiki/File:Manabe-nouen201605-01.jpg" },
    Photo { slug: "hirosaki", focus_y: 0.55, author: "掬茶", license: "CC BY-SA 4.0", source: "https://commons.wikimedia.org/wiki/File:Hirosaki_Castle_Keep_Tower_20220508.jpg" },
    Photo { slug: "tomakomai", focus_y: 0.55, author: "Nryate", license: "CC BY-SA 4.0", source: "https://commons.wikimedia.org/wiki/File:Skyline_of_Tomakomai_City.jpg" },
    Photo {
        slug: "hachinohe",
        focus_y: 0.62,
        author: "くろふね",
        license: "CC BY 3.0",
        source: "https://commons.wikimedia.org/wiki/File:%E5%85%AB%E6%88%B8%E5%B8%82%E6%B0%B4%E7%94%A3%E7%A7%91%E5%AD%A6%E9%A4%A8%E4%BB%98%E8%BF%91%E3%81%AE%E9%A2%A8%E6%99%AF_-_panoramio.jpg",
    },
    Photo {
        slug: "hakodate",
        focus_y: 0.6,
        author: "T DMY",
        license: "CC BY 3.0",
        source: "https://commons.wikimedia.org/wiki/File:Direction_of_Hakodate_city_from_Mt.Hakodate%EF%BC%8F_%E5%87%BD%E9%A4%A8%E5%B1%B1%E3%82%88%E3%82%8A%E5%B8%82%E8%A1%97_-_panoramio.jpg",
    },
    Photo { slug: "aomori", focus_y: 0.55, author: "Angaurits", license: "Public domain", source: "https://commons.wikimedia.org/wiki/File:Aomori_city_from_Hakkoda.jpg" },
    Photo {
        slug: "morioka",
        focus_y: 0.6,
        author: "掬茶",
        license: "CC BY-SA 4.0",
        source: "https://commons.wikimedia.org/wiki/File:Landscape_of_Morioka_City_seen_from_Malios_20220402b.jpg",
    },
    Photo {
        slug: "akita", focus_y: 0.55, author: "掬茶", license: "CC BY-SA 3.0", source: "https://commons.wikimedia.org/wiki/File:View_of_Akita_city_from_Kubota_Castle_05.jpg"
    },
    Photo {
        slug: "naha",
        focus_y: 0.55,
        author: "Kugel~commonswiki",
        license: "CC BY-SA 4.0",
        source: "https://commons.wikimedia.org/wiki/File:Panorama_view_of_Naha_from_Shuri_Castle_202011.jpg",
    },
    Photo { slug: "asahikawa", focus_y: 0.66, author: "Masal64", license: "CC0", source: "https://commons.wikimedia.org/wiki/File:Cityscape_of_Asahikawa_from_Mt._Arashiyama.jpg" },
    Photo {
        slug: "miyazaki",
        focus_y: 0.6,
        author: "Sanjo",
        license: "CC BY-SA 4.0",
        source: "https://commons.wikimedia.org/wiki/File:NW_View_from_Amu_Plaza_Miyazaki_20231223.jpg",
    },
    Photo {
        slug: "nagasaki",
        focus_y: 0.55,
        author: "663highland",
        license: "CC BY 2.5",
        source: "https://commons.wikimedia.org/wiki/File:Nagasaki_City_view_from_Mt_Inasa02s5.jpg",
    },
    Photo { slug: "oita", focus_y: 0.64, author: "Tabitan", license: "CC BY-SA 4.0", source: "https://commons.wikimedia.org/wiki/File:Oita_city_seen_from_Ryozen.jpg" },
];

fn index(version: &str) -> usize {
    let mut parts = version.split('.').map(|n| n.parse::<usize>().unwrap_or(0));
    let (major, minor) = (parts.next().unwrap_or(0), parts.next().unwrap_or(0));
    (major.max(1) - 1) * 10 + minor
}

/// `3.0.2` → `Chitose`. Empty once the list runs out.
pub fn codename(version: &str) -> &'static str {
    CITIES.get(index(version)).copied().unwrap_or("")
}

/// `3.0.2` → `3.0`.
pub fn major_minor(version: &str) -> &str {
    version.match_indices('.').nth(1).map_or(version, |(i, _)| &version[..i])
}

/// The minor release after this one, for trying the update screens.
pub fn next_version(version: &str) -> String {
    let mut parts = version.split('.').map(|n| n.parse::<usize>().unwrap_or(0));
    let (major, minor) = (parts.next().unwrap_or(0), parts.next().unwrap_or(0));
    format!("{major}.{}.0", minor + 1)
}

pub fn photo(version: &str) -> Option<&'static Photo> {
    PHOTOS.get(index(version).checked_sub(CITIES.len() - PHOTOS.len())?)
}

impl Photo {
    pub fn path(&self) -> String {
        format!("cities/{}.webp", self.slug)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_advance_with_the_minor_version() {
        for (version, city) in
            [("1.0.0", "Utashinai"), ("2.4.2", "Wakkanai"), ("2.5.0", "Abashiri"), ("3.0.0", "Chitose"), ("3.0.9", "Chitose"), ("3.1.0", "Otaru"), ("4.7.0", "Ōita"), ("4.8.0", "")]
        {
            assert_eq!(codename(version), city, "{version}");
        }
        assert_eq!(major_minor("3.10.2"), "3.10");
        assert_eq!(next_version("3.9.4"), "3.10.0");
    }

    #[test]
    fn every_city_from_this_release_on_has_a_credited_photo() {
        for (i, city) in CITIES.iter().enumerate().skip(CITIES.len() - PHOTOS.len()) {
            let p = photo(&format!("{}.{}.0", i / 10 + 1, i % 10)).unwrap();
            let plain = city.to_lowercase().replace('ō', "o");
            assert_eq!(p.slug, plain);
            assert!(!p.author.is_empty() && !p.license.is_empty() && p.source.starts_with("https://commons.wikimedia.org/wiki/File:"));
            let file = crate::Assets::get(&p.path()).unwrap_or_else(|| panic!("no photo of {city}"));
            assert!(image::load_from_memory(&file.data).is_ok(), "{city}");
        }
        assert!(photo(VERSION).is_some());
    }
}
