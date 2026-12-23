//! Postman-compatible dynamic variables (`{{$guid}}`, `{{$randomEmail}}`, …), shared by
//! request resolution, autocomplete and `replaceIn` in scripts.
//!
//! Generated hosts and emails stay under `example.com` so test data never reaches a real
//! domain; image URLs use placeholder services.

use chrono::{Duration, SecondsFormat, Utc};
use uuid::Uuid;

/// Every supported name, as offered by autocomplete. Lookup ignores case.
pub const DYNAMIC_VAR_NAMES: &[&str] = &[
    // Common
    "$guid", "$timestamp", "$isoTimestamp", "$randomUUID",
    // Blitz extras
    "$timestampMs", "$date", "$randomDomain", "$randomSlug",
    // Text, numbers and colors
    "$randomAlphaNumeric", "$randomBoolean", "$randomInt", "$randomColor", "$randomHexColor",
    "$randomAbbreviation",
    // Internet
    "$randomIP", "$randomIPV6", "$randomMACAddress", "$randomPassword", "$randomLocale",
    "$randomUserAgent", "$randomProtocol", "$randomSemver", "$randomDomainName",
    "$randomDomainSuffix", "$randomDomainWord", "$randomEmail", "$randomExampleEmail",
    "$randomUserName", "$randomUrl",
    // People and jobs
    "$randomFirstName", "$randomLastName", "$randomFullName", "$randomNamePrefix",
    "$randomNameSuffix", "$randomJobArea", "$randomJobDescriptor", "$randomJobTitle",
    "$randomJobType",
    // Phone and address
    "$randomPhoneNumber", "$randomPhoneNumberExt", "$randomCity", "$randomStreetName",
    "$randomStreetAddress", "$randomCountry", "$randomCountryCode", "$randomLatitude",
    "$randomLongitude",
    // Images
    "$randomAvatarImage", "$randomImageUrl", "$randomAbstractImage", "$randomAnimalsImage",
    "$randomBusinessImage", "$randomCatsImage", "$randomCityImage", "$randomFoodImage",
    "$randomNightlifeImage", "$randomFashionImage", "$randomPeopleImage", "$randomNatureImage",
    "$randomSportsImage", "$randomTransportImage", "$randomImageDataUri",
    // Finance
    "$randomBankAccount", "$randomBankAccountName", "$randomCreditCardMask",
    "$randomBankAccountBic", "$randomBankAccountIban", "$randomTransactionType",
    "$randomCurrencyCode", "$randomCurrencyName", "$randomCurrencySymbol", "$randomBitcoin",
    // Business
    "$randomCompanyName", "$randomCompanySuffix", "$randomBs", "$randomBsAdjective",
    "$randomBsBuzz", "$randomBsNoun", "$randomCatchPhrase", "$randomCatchPhraseAdjective",
    "$randomCatchPhraseDescriptor", "$randomCatchPhraseNoun",
    // Databases
    "$randomDatabaseColumn", "$randomDatabaseType", "$randomDatabaseCollation",
    "$randomDatabaseEngine",
    // Dates
    "$randomDateFuture", "$randomDatePast", "$randomDateRecent", "$randomWeekday",
    "$randomMonth",
    // Files
    "$randomFileName", "$randomFileType", "$randomFileExt", "$randomCommonFileName",
    "$randomCommonFileType", "$randomCommonFileExt", "$randomFilePath", "$randomDirectoryPath",
    "$randomMimeType",
    // Stores
    "$randomPrice", "$randomProduct", "$randomProductAdjective", "$randomProductMaterial",
    "$randomProductName", "$randomDepartment",
    // Grammar
    "$randomNoun", "$randomVerb", "$randomIngverb", "$randomAdjective", "$randomWord",
    "$randomWords", "$randomPhrase",
    // Lorem ipsum
    "$randomLoremWord", "$randomLoremWords", "$randomLoremSentence", "$randomLoremSentences",
    "$randomLoremParagraph", "$randomLoremParagraphs", "$randomLoremText", "$randomLoremSlug",
    "$randomLoremLines",
];

const COUNTRIES: &[(&str, &str)] = &[
    ("United States", "US"), ("United Kingdom", "GB"), ("Germany", "DE"), ("Japan", "JP"),
    ("France", "FR"), ("Canada", "CA"), ("Australia", "AU"), ("Netherlands", "NL"),
    ("Sweden", "SE"), ("Singapore", "SG"), ("Vietnam", "VN"), ("Brazil", "BR"),
];
const CURRENCIES: &[(&str, &str, &str)] = &[
    ("USD", "US Dollar", "$"), ("EUR", "Euro", "€"), ("GBP", "Pound Sterling", "£"),
    ("JPY", "Yen", "¥"), ("INR", "Indian Rupee", "₹"), ("KRW", "Won", "₩"),
    ("VND", "Dong", "₫"), ("CHF", "Swiss Franc", "CHF"),
];
const LOREM: &[&str] = &[
    "lorem", "ipsum", "dolor", "sit", "amet", "consectetur", "adipisci", "velit", "sed", "quia",
    "tempora", "incidunt", "labore", "magnam", "aliquam", "quaerat", "voluptatem", "nostrum",
    "ullam", "corporis", "suscipit", "nisi", "commodi", "eaque", "ipsa", "quae",
];
const COMMON_EXT: &[&str] = &["pdf", "jpg", "png", "gif", "mp3", "mp4", "html", "txt", "csv", "zip"];
const FILE_EXT: &[&str] = &["war", "book", "fsc", "wasm", "epub", "rtf", "odt", "jar", "ics", "xspf"];

/// Uniform enough for test data; `max` must be non-zero. The low 62 bits of a v4 UUID
/// are random.
fn below(max: u64) -> u64 {
    (Uuid::new_v4().as_u128() as u64 & ((1 << 62) - 1)) % max
}

fn pick<T: Copy>(list: &[T]) -> T {
    list[below(list.len() as u64) as usize]
}

fn chars(alphabet: &[u8], len: usize) -> String {
    (0..len).map(|_| pick(alphabet) as char).collect()
}

fn digits(len: usize) -> String {
    chars(b"0123456789", len)
}

fn var(name: &str) -> String {
    resolve_dynamic_var(name).unwrap_or_default()
}

fn repeat(name: &str, count: u64, sep: &str) -> String {
    (0..count).map(|_| var(name)).collect::<Vec<_>>().join(sep)
}

fn capitalize(s: &str) -> String {
    let mut it = s.chars();
    it.next().map(|c| c.to_uppercase().chain(it).collect()).unwrap_or_default()
}

fn slug(s: &str) -> String {
    s.to_lowercase().replace(' ', "_")
}

/// Same text as JavaScript's `Date.prototype.toString`, which Postman emits.
fn js_date(offset_secs: i64) -> String {
    (Utc::now() + Duration::seconds(offset_secs))
        .format("%a %b %d %Y %H:%M:%S GMT+0000 (Coordinated Universal Time)")
        .to_string()
}

/// German-format IBAN with valid check digits (ISO 7064 mod 97).
fn iban() -> String {
    let bban = digits(18);
    // "DE00" moved to the end, letters as numbers: D=13, E=14.
    let rem = format!("{bban}131400")
        .bytes()
        .fold(0u32, |acc, b| (acc * 10 + u32::from(b - b'0')) % 97);
    format!("DE{:02}{bban}", 98 - rem)
}

/// Value for a dynamic variable name including its `$`, or `None` when it is unknown.
pub fn resolve_dynamic_var(name: &str) -> Option<String> {
    const DAY: u64 = 86_400;
    let key = name.trim().to_lowercase();
    Some(match key.as_str() {
        "$guid" | "$randomuuid" => Uuid::new_v4().to_string(),
        "$timestamp" => Utc::now().timestamp().to_string(),
        "$timestampms" => Utc::now().timestamp_millis().to_string(),
        "$isotimestamp" => Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true),
        "$date" => Utc::now().format("%Y-%m-%d").to_string(),

        "$randomalphanumeric" => chars(b"abcdefghijklmnopqrstuvwxyz0123456789", 10),
        "$randomboolean" => (below(2) == 0).to_string(),
        "$randomint" => below(1001).to_string(),
        "$randomcolor" => pick(&["red", "green", "blue", "yellow", "purple", "teal", "fuchsia", "orange", "silver", "indigo"]).into(),
        "$randomhexcolor" => format!("#{:06x}", below(0x100_0000)),
        "$randomabbreviation" => pick(&["SQL", "PCI", "JSON", "HTTP", "XML", "TCP", "API", "SSL", "RAM", "CSS"]).into(),

        "$randomip" | "$randomipv4" => format!("{}.{}.{}.{}", 1 + below(254), below(256), below(256), 1 + below(254)),
        "$randomipv6" => (0..8).map(|_| format!("{:04x}", below(0x1_0000))).collect::<Vec<_>>().join(":"),
        "$randommacaddress" => (0..6).map(|_| format!("{:02x}", below(256))).collect::<Vec<_>>().join(":"),
        "$randompassword" => chars(b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789", 15),
        "$randomlocale" => pick(&["en", "fr", "de", "ja", "vi", "es", "pt", "nl", "sv", "ko"]).into(),
        "$randomuseragent" => pick(&[
            "Mozilla/5.0 (Macintosh; Intel Mac OS X 14_5) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.5 Safari/605.1.15",
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36",
            "Mozilla/5.0 (X11; Linux x86_64; rv:128.0) Gecko/20100101 Firefox/128.0",
        ]).into(),
        "$randomprotocol" => pick(&["http", "https"]).into(),
        "$randomsemver" => format!("{}.{}.{}", below(10), below(10), below(10)),
        "$randomdomain" => format!("svc-{}.example.com", &Uuid::new_v4().to_string()[..6]),
        "$randomdomainname" => format!("{}.example.com", var("$randomdomainword")),
        "$randomdomainsuffix" => pick(&["com", "net", "org", "io", "info", "biz"]).into(),
        "$randomdomainword" => var("$randomfirstname").to_lowercase(),
        "$randomemail" | "$randomexampleemail" => format!("user_{}@example.com", &Uuid::new_v4().to_string()[..8]),
        "$randomusername" => format!("{}_{}{}", var("$randomfirstname"), var("$randomlastname"), below(100)),
        "$randomurl" => format!("https://{}", var("$randomdomainname")),

        "$randomfirstname" => pick(&["Alice", "Bob", "Carol", "David", "Emma", "Frank", "Grace", "Henry", "Ivy", "Jack"]).into(),
        "$randomlastname" => pick(&["Smith", "Johnson", "Williams", "Brown", "Jones", "Garcia", "Miller", "Davis", "Taylor", "Wilson"]).into(),
        "$randomfullname" => format!("{} {}", var("$randomfirstname"), var("$randomlastname")),
        "$randomnameprefix" => pick(&["Mr.", "Mrs.", "Ms.", "Miss", "Dr."]).into(),
        "$randomnamesuffix" => pick(&["Jr.", "Sr.", "I", "II", "III", "MD", "DDS", "PhD"]).into(),
        "$randomjobarea" => pick(&["Mobility", "Intranet", "Configuration", "Branding", "Usability", "Security", "Accounts", "Markets"]).into(),
        "$randomjobdescriptor" => pick(&["Senior", "Chief", "Corporate", "Forward", "Lead", "Regional", "Global", "Principal"]).into(),
        "$randomjobtype" => pick(&["Supervisor", "Manager", "Coordinator", "Engineer", "Analyst", "Architect", "Designer", "Consultant"]).into(),
        "$randomjobtitle" => format!("{} {} {}", var("$randomjobdescriptor"), var("$randomjobarea"), var("$randomjobtype")),

        // 555-01xx is reserved for fiction.
        "$randomphonenumber" => format!("{}-555-01{}", 200 + below(800), digits(2)),
        "$randomphonenumberext" => format!("{:02}-{}", 1 + below(99), var("$randomphonenumber")),
        "$randomcity" => pick(&["New York", "London", "Tokyo", "Paris", "Berlin", "Sydney", "San Francisco", "Toronto", "Singapore", "Amsterdam"]).into(),
        "$randomstreetname" => format!("{} {}", var("$randomlastname"), pick(&["Street", "Avenue", "Road", "Lane", "Drive", "Court"])),
        "$randomstreetaddress" => format!("{} {}", 1 + below(9999), var("$randomstreetname")),
        "$randomcountry" => pick(COUNTRIES).0.into(),
        "$randomcountrycode" => pick(COUNTRIES).1.into(),
        "$randomlatitude" => format!("{:.4}", below(1_800_001) as f64 / 10_000.0 - 90.0),
        "$randomlongitude" => format!("{:.4}", below(3_600_001) as f64 / 10_000.0 - 180.0),

        "$randomavatarimage" => format!("https://i.pravatar.cc/128?u={}", below(100_000)),
        "$randomimageurl" | "$randomabstractimage" | "$randomanimalsimage" | "$randombusinessimage"
        | "$randomcatsimage" | "$randomcityimage" | "$randomfoodimage" | "$randomnightlifeimage"
        | "$randomfashionimage" | "$randompeopleimage" | "$randomnatureimage"
        | "$randomsportsimage" | "$randomtransportimage" => {
            let topic = key.trim_start_matches("$random").trim_end_matches("image").trim_end_matches("imageurl");
            let sep = if topic.is_empty() { "" } else { "-" };
            format!("https://picsum.photos/seed/{topic}{sep}{}/640/480", below(100_000))
        }
        "$randomimagedatauri" => format!(
            "data:image/svg+xml;charset=UTF-8,%3Csvg%20xmlns%3D%22http%3A%2F%2Fwww.w3.org%2F2000%2Fsvg%22%20width%3D%22640%22%20height%3D%22480%22%3E%3Crect%20width%3D%22100%25%22%20height%3D%22100%25%22%20fill%3D%22%23{:06x}%22%2F%3E%3C%2Fsvg%3E",
            below(0x100_0000)
        ),

        "$randombankaccount" => digits(8),
        "$randombankaccountname" => format!("{} Account", pick(&["Savings", "Checking", "Money Market", "Investment", "Home Loan", "Credit Card"])),
        "$randomcreditcardmask" => digits(4),
        "$randombankaccountbic" => format!("{}{}{}", chars(b"ABCDEFGHIJKLMNOPQRSTUVWXYZ", 4), var("$randomcountrycode"), chars(b"ABCDEFGHIJKLMNPQRSTUVWXYZ23456789", 2)),
        "$randombankaccountiban" => iban(),
        "$randomtransactiontype" => pick(&["invoice", "payment", "deposit", "withdrawal"]).into(),
        "$randomcurrencycode" => pick(CURRENCIES).0.into(),
        "$randomcurrencyname" => pick(CURRENCIES).1.into(),
        "$randomcurrencysymbol" => pick(CURRENCIES).2.into(),
        "$randombitcoin" => format!("{}{}", pick(&["1", "3"]), chars(b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz", 33)),

        "$randomcompanyname" => format!("{} {}", var("$randomlastname"), var("$randomcompanysuffix")),
        "$randomcompanysuffix" => pick(&["Inc", "LLC", "Group", "and Sons"]).into(),
        "$randombs" => format!("{} {} {}", var("$randombsbuzz"), var("$randombsadjective"), var("$randombsnoun")),
        "$randombsadjective" => pick(&["viral", "24/7", "scalable", "end-to-end", "real-time", "seamless", "robust", "global"]).into(),
        "$randombsbuzz" => pick(&["repurpose", "harness", "transition", "streamline", "synergize", "deploy", "scale", "embrace"]).into(),
        "$randombsnoun" => pick(&["e-services", "markets", "interfaces", "platforms", "channels", "metrics", "networks", "solutions"]).into(),
        "$randomcatchphrase" => format!("{} {} {}", var("$randomcatchphraseadjective"), var("$randomcatchphrasedescriptor"), var("$randomcatchphrasenoun")),
        "$randomcatchphraseadjective" => pick(&["Adaptive", "Advanced", "Balanced", "Customizable", "Intuitive", "Networked", "Optimized", "Secured"]).into(),
        "$randomcatchphrasedescriptor" => pick(&["bandwidth-monitored", "client-driven", "asynchronous", "modular", "multi-tasking", "real-time", "stable", "zero-defect"]).into(),
        "$randomcatchphrasenoun" => pick(&["encryption", "installation", "architecture", "database", "framework", "middleware", "toolset", "workforce"]).into(),

        "$randomdatabasecolumn" => pick(&["id", "title", "name", "email", "status", "token", "group", "category", "createdAt", "updatedAt"]).into(),
        "$randomdatabasetype" => pick(&["int", "tinyint", "varchar", "text", "date", "datetime", "decimal", "double", "point", "blob"]).into(),
        "$randomdatabasecollation" => pick(&["utf8_unicode_ci", "utf8_general_ci", "utf8_bin", "ascii_bin", "ascii_general_ci", "cp1250_bin"]).into(),
        "$randomdatabaseengine" => pick(&["InnoDB", "MyISAM", "MEMORY", "CSV", "BLACKHOLE", "ARCHIVE"]).into(),

        "$randomdatefuture" => js_date(1 + below(365 * DAY) as i64),
        "$randomdatepast" => js_date(-1 - below(365 * DAY) as i64),
        "$randomdaterecent" => js_date(-1 - below(DAY) as i64),
        "$randomweekday" => pick(&["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"]).into(),
        "$randommonth" => pick(&["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"]).into(),

        "$randomfilename" => format!("{}.{}", slug(&repeat("$randomword", 3, " ")), var("$randomfileext")),
        "$randomcommonfilename" => format!("{}.{}", slug(&repeat("$randomword", 3, " ")), var("$randomcommonfileext")),
        "$randomfiletype" => pick(&["model", "application", "font", "message", "chemical", "x-shader"]).into(),
        "$randomcommonfiletype" => pick(&["video", "audio", "image", "text", "application"]).into(),
        "$randomfileext" => pick(FILE_EXT).into(),
        "$randomcommonfileext" => pick(COMMON_EXT).into(),
        "$randomdirectorypath" => pick(&["/usr/bin", "/usr/local/src", "/var/log", "/home/user", "/opt/lib", "/etc/mail", "/tmp"]).into(),
        "$randomfilepath" => format!("{}/{}", var("$randomdirectorypath"), var("$randomcommonfilename")),
        "$randommimetype" => pick(&["application/json", "application/pdf", "application/zip", "audio/mpeg", "image/png", "image/svg+xml", "text/csv", "text/html", "video/mp4"]).into(),

        "$randomprice" => format!("{}.{}", below(1000), digits(2)),
        "$randomproduct" => pick(&["Towels", "Pizza", "Pants", "Shoes", "Table", "Chair", "Keyboard", "Soap", "Bike", "Hat"]).into(),
        "$randomproductadjective" => pick(&["Unbranded", "Incredible", "Tasty", "Handcrafted", "Refined", "Sleek", "Practical", "Rustic"]).into(),
        "$randomproductmaterial" => pick(&["Steel", "Plastic", "Leather", "Wooden", "Cotton", "Granite", "Rubber", "Concrete"]).into(),
        "$randomproductname" => format!("{} {} {}", var("$randomproductadjective"), var("$randomproductmaterial"), var("$randomproduct")),
        "$randomdepartment" => pick(&["Tools", "Movies", "Electronics", "Books", "Clothing", "Garden", "Toys", "Grocery"]).into(),

        "$randomnoun" => pick(&["matrix", "bus", "bandwidth", "driver", "protocol", "array", "sensor", "firewall", "panel", "port"]).into(),
        "$randomverb" => pick(&["parse", "quantify", "navigate", "bypass", "copy", "index", "connect", "generate", "compress", "transmit"]).into(),
        "$randomingverb" => pick(&["parsing", "synthesizing", "navigating", "backing up", "copying", "indexing", "connecting", "generating", "compressing", "transmitting"]).into(),
        "$randomadjective" => pick(&["auxiliary", "multi-byte", "back-end", "wireless", "virtual", "digital", "redundant", "optical", "open-source", "neural"]).into(),
        "$randomword" => pick(&["payload", "service", "cluster", "gateway", "token", "request", "client", "response", "metric", "pipeline"]).into(),
        "$randomwords" => repeat("$randomword", 2 + below(3), " "),
        "$randomphrase" => format!(
            "You can't {} the {} without {} the {} {}!",
            var("$randomverb"), var("$randomnoun"), var("$randomingverb"), var("$randomadjective"), var("$randomnoun")
        ),
        "$randomslug" => format!("{}-{}", repeat("$randomword", 2, "-"), 100 + below(900)),

        "$randomloremword" => pick(LOREM).into(),
        "$randomloremwords" => repeat("$randomloremword", 3, " "),
        "$randomloremsentence" => format!("{}.", capitalize(&repeat("$randomloremword", 4 + below(7), " "))),
        "$randomloremsentences" => repeat("$randomloremsentence", 2 + below(5), " "),
        "$randomloremparagraph" => repeat("$randomloremsentence", 3 + below(4), " "),
        "$randomloremparagraphs" => repeat("$randomloremparagraph", 3, "\n"),
        "$randomloremtext" => repeat("$randomloremsentence", 1 + below(6), " "),
        "$randomloremslug" => repeat("$randomloremword", 3, "-"),
        "$randomloremlines" => repeat("$randomloremsentence", 1 + below(5), "\n"),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_listed_name_resolves_to_a_plain_value() {
        for name in DYNAMIC_VAR_NAMES {
            for _ in 0..20 {
                let v = resolve_dynamic_var(name).unwrap_or_else(|| panic!("{name} is not implemented"));
                assert!(!v.trim().is_empty(), "{name} is empty");
                // `"` or `\` would break the JSON bodies these are pasted into.
                assert!(!v.contains("{{") && !v.contains('"') && !v.contains('\\'), "{name}: {v}");
            }
        }
        let mut unique: Vec<_> = DYNAMIC_VAR_NAMES.iter().map(|n| n.to_lowercase()).collect();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), DYNAMIC_VAR_NAMES.len());
        assert_eq!(resolve_dynamic_var("$randomNope"), None);
    }

    #[test]
    fn formatted_values_match_postman() {
        let iso = var("$isoTimestamp");
        assert!(iso.ends_with('Z') && iso.len() == 24, "{iso}");
        assert_eq!(var("$randomPassword").len(), 15);
        assert_eq!(var("$randomIPV6").split(':').count(), 8);
        assert!(var("$randomDateFuture").contains(" GMT+0000 "));
        assert!(var("$randomCatsImage").starts_with("https://picsum.photos/seed/cats-"));
        assert!(!var("$randomImageUrl").contains("image"), "{}", var("$randomImageUrl"));
        assert!((-90.0..=90.0).contains(&var("$randomLatitude").parse::<f64>().unwrap()));
        let iban = var("$randomBankAccountIban");
        let rem = format!("{}1314{}", &iban[4..], &iban[2..4])
            .bytes()
            .fold(0u32, |acc, b| (acc * 10 + u32::from(b - b'0')) % 97);
        assert_eq!(rem, 1, "{iban}");
    }
}
