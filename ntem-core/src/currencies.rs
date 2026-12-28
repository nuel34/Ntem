//! Every currency the exchange rates cover, and what people call them.

/// Code, name, places it is used in, and words for the money itself. Where
/// currencies share a word or a place, the first one listed is meant.
type Currency = (&'static str, &'static str, &'static str, &'static str);

#[rustfmt::skip]
const CURRENCIES: &[Currency] = &[
    ("USD", "US dollars", "us,usa,u.s,america,american,united states,ecuador,el salvador,puerto rico", "dollar,$,us$,buck"),
    ("EUR", "Euros", "eu,europe,european,eurozone,germany,german,france,french,italy,italian,spain,spanish,netherlands,dutch,belgium,belgian,austria,austrian,ireland,irish,portugal,portuguese,greece,greek,finland,finnish,slovakia,slovenia,estonia,latvia,lithuania,luxembourg,malta,cyprus,croatia,monaco,montenegro,kosovo", "euro,€"),
    ("GBP", "British pounds", "uk,u.k,britain,british,great britain,england,english,scotland,wales,united kingdom", "pound,£,sterling,pound sterling,pounds sterling,quid"),
    ("GHS", "Ghanaian cedis", "ghana,ghanaian,gh", "cedi,₵,gh₵,¢,gh¢,ghc"),
    ("NGN", "Nigerian naira", "nigeria,nigerian", "naira,₦"),
    ("JPY", "Japanese yen", "japan,japanese", "yen,¥"),
    ("CNY", "Chinese yuan", "china,chinese", "yuan,renminbi,rmb,yuan renminbi"),
    ("INR", "Indian rupees", "india,indian", "rupee,₹"),
    ("CHF", "Swiss francs", "switzerland,swiss,liechtenstein", "franc"),
    ("CAD", "Canadian dollars", "canada,canadian", "dollar,c$,ca$,loonie"),
    ("AUD", "Australian dollars", "australia,australian,aussie,nauru", "dollar,a$,au$"),
    ("NZD", "New Zealand dollars", "new zealand,nz,cook islands,niue", "dollar,nz$,kiwi"),
    ("ZAR", "South African rand", "south africa,south african", "rand"),
    ("KES", "Kenyan shillings", "kenya,kenyan", "shilling,ksh"),
    ("XOF", "West African CFA francs", "west african cfa,west african,west africa,cfa,ivory coast,ivorian,cote d'ivoire,senegal,senegalese,mali,malian,burkina faso,togo,togolese,benin,beninese,niger,nigerien,guinea-bissau,guinea bissau", "franc,cfa,cfa franc,franc cfa"),
    ("XAF", "Central African CFA francs", "central african cfa,central african,central africa,cameroon,cameroonian,chad,chadian,gabon,gabonese,congo brazzaville,equatorial guinea,central african republic", "franc,cfa,cfa franc,franc cfa"),
    ("MXN", "Mexican pesos", "mexico,mexican", "peso,mex$"),
    ("BRL", "Brazilian reais", "brazil,brazilian", "real,reai,r$"),
    ("KRW", "South Korean won", "south korea,south korean,korea,korean", "won,₩"),
    ("RUB", "Russian rubles", "russia,russian", "ruble,rouble,₽"),
    ("TRY", "Turkish lira", "turkey,turkish,turkiye", "lira,₺"),
    ("AED", "UAE dirhams", "uae,u.a.e,emirati,emirates,united arab emirates,dubai,abu dhabi", "dirham"),
    ("SAR", "Saudi riyals", "saudi,saudi arabia,saudi arabian", "riyal"),
    ("ILS", "Israeli shekels", "israel,israeli,palestine,palestinian,new israeli", "shekel,sheqel,new shekel,₪"),
    ("SEK", "Swedish kronor", "sweden,swedish", "krona,kronor"),
    ("NOK", "Norwegian kroner", "norway,norwegian", "krone,kroner"),
    ("DKK", "Danish kroner", "denmark,danish,greenland", "krone,kroner"),
    ("PLN", "Polish zloty", "poland,polish", "zloty,zł,zlotie"),
    ("CZK", "Czech koruna", "czech,czechia,czech republic", "koruna,korun,koruny,crown,kč"),
    ("HUF", "Hungarian forints", "hungary,hungarian", "forint"),
    ("RON", "Romanian lei", "romania,romanian", "leu,lei"),
    ("UAH", "Ukrainian hryvnias", "ukraine,ukrainian", "hryvnia,₴"),
    ("SGD", "Singapore dollars", "singapore,singaporean", "dollar,s$"),
    ("HKD", "Hong Kong dollars", "hong kong", "dollar,hk$"),
    ("TWD", "New Taiwan dollars", "taiwan,taiwanese,new taiwan", "dollar,nt$"),
    ("THB", "Thai baht", "thailand,thai", "baht,฿"),
    ("VND", "Vietnamese dong", "vietnam,vietnamese", "dong,₫"),
    ("IDR", "Indonesian rupiah", "indonesia,indonesian", "rupiah"),
    ("MYR", "Malaysian ringgit", "malaysia,malaysian", "ringgit,rm"),
    ("PHP", "Philippine pesos", "philippines,philippine,filipino", "peso,₱"),
    ("EGP", "Egyptian pounds", "egypt,egyptian", "pound"),
    ("PKR", "Pakistani rupees", "pakistan,pakistani", "rupee"),
    ("KWD", "Kuwaiti dinars", "kuwait,kuwaiti", "dinar"),
    ("QAR", "Qatari riyals", "qatar,qatari", "riyal,rial"),
    ("OMR", "Omani rials", "oman,omani", "rial"),
    ("MAD", "Moroccan dirhams", "morocco,moroccan,western sahara", "dirham"),
    ("UGX", "Ugandan shillings", "uganda,ugandan", "shilling,ush"),
    ("TZS", "Tanzanian shillings", "tanzania,tanzanian", "shilling,tsh"),
    ("RWF", "Rwandan francs", "rwanda,rwandan", "franc"),
    ("ETB", "Ethiopian birr", "ethiopia,ethiopian", "birr"),
    ("ZMW", "Zambian kwacha", "zambia,zambian", "kwacha"),
    ("MWK", "Malawian kwacha", "malawi,malawian", "kwacha"),
    ("BWP", "Botswana pula", "botswana,motswana", "pula"),
    ("NAD", "Namibian dollars", "namibia,namibian", "dollar,n$"),
    ("ZWG", "Zimbabwe gold", "zimbabwe,zimbabwean", "gold,zig,dollar"),
    ("ZWL", "Old Zimbabwean dollars", "old zimbabwean,old zimbabwe", "dollar"),
    ("MZN", "Mozambican meticais", "mozambique,mozambican", "metical,meticai"),
    ("AOA", "Angolan kwanzas", "angola,angolan", "kwanza"),
    ("CDF", "Congolese francs", "congo,congolese,dr congo,drc,democratic republic of congo,democratic republic of the congo", "franc"),
    ("SLE", "Sierra Leonean leones", "sierra leone,sierra leonean", "leone"),
    ("SLL", "Old Sierra Leonean leones", "old sierra leonean,old sierra leone", "leone"),
    ("LRD", "Liberian dollars", "liberia,liberian", "dollar,l$"),
    ("GMD", "Gambian dalasi", "gambia,gambian", "dalasi"),
    ("GNF", "Guinean francs", "guinea,guinean", "franc"),
    ("CVE", "Cape Verdean escudos", "cape verde,cape verdean,cabo verde", "escudo"),
    ("MRU", "Mauritanian ouguiyas", "mauritania,mauritanian", "ouguiya"),
    ("DZD", "Algerian dinars", "algeria,algerian", "dinar"),
    ("TND", "Tunisian dinars", "tunisia,tunisian", "dinar"),
    ("LYD", "Libyan dinars", "libya,libyan", "dinar"),
    ("SDG", "Sudanese pounds", "sudan,sudanese", "pound"),
    ("SSP", "South Sudanese pounds", "south sudan,south sudanese", "pound"),
    ("SOS", "Somali shillings", "somalia,somali,somalian", "shilling"),
    ("DJF", "Djiboutian francs", "djibouti,djiboutian", "franc"),
    ("ERN", "Eritrean nakfa", "eritrea,eritrean", "nakfa"),
    ("BIF", "Burundian francs", "burundi,burundian", "franc"),
    ("KMF", "Comorian francs", "comoros,comorian,comoro", "franc"),
    ("MGA", "Malagasy ariary", "madagascar,malagasy", "ariary"),
    ("MUR", "Mauritian rupees", "mauritius,mauritian", "rupee"),
    ("SCR", "Seychellois rupees", "seychelles,seychellois", "rupee"),
    ("LSL", "Lesotho maloti", "lesotho,basotho", "loti,maloti"),
    ("SZL", "Swazi emalangeni", "eswatini,swaziland,swazi", "lilangeni,emalangeni"),
    ("STN", "Sao Tome dobras", "sao tome,sao tome and principe,santomean", "dobra"),
    ("SHP", "Saint Helena pounds", "saint helena,st helena", "pound"),
    ("ARS", "Argentine pesos", "argentina,argentine,argentinian", "peso"),
    ("CLP", "Chilean pesos", "chile,chilean", "peso"),
    ("CLF", "Chilean units of account", "chilean", "unit of account,unidad de fomento,uf"),
    ("COP", "Colombian pesos", "colombia,colombian", "peso"),
    ("PEN", "Peruvian soles", "peru,peruvian", "sol,sole"),
    ("UYU", "Uruguayan pesos", "uruguay,uruguayan", "peso"),
    ("PYG", "Paraguayan guaranies", "paraguay,paraguayan", "guarani,guaranie"),
    ("BOB", "Bolivian bolivianos", "bolivia,bolivian", "boliviano"),
    ("VES", "Venezuelan bolivars", "venezuela,venezuelan", "bolivar,bolivare,bolívar,bolívare"),
    ("GYD", "Guyanese dollars", "guyana,guyanese", "dollar"),
    ("SRD", "Surinamese dollars", "suriname,surinamese,surinam", "dollar"),
    ("CRC", "Costa Rican colones", "costa rica,costa rican", "colon,colone"),
    ("CUP", "Cuban pesos", "cuba,cuban", "peso"),
    ("DOP", "Dominican pesos", "dominican republic,dominican", "peso"),
    ("GTQ", "Guatemalan quetzales", "guatemala,guatemalan", "quetzal,quetzale"),
    ("HNL", "Honduran lempiras", "honduras,honduran", "lempira"),
    ("NIO", "Nicaraguan cordobas", "nicaragua,nicaraguan", "cordoba"),
    ("PAB", "Panamanian balboas", "panama,panamanian", "balboa"),
    ("HTG", "Haitian gourdes", "haiti,haitian", "gourde"),
    ("JMD", "Jamaican dollars", "jamaica,jamaican", "dollar,j$"),
    ("TTD", "Trinidad and Tobago dollars", "trinidad and tobago,trinidad,trinidadian", "dollar,tt$"),
    ("BBD", "Barbadian dollars", "barbados,barbadian", "dollar"),
    ("BSD", "Bahamian dollars", "bahamas,bahamian", "dollar"),
    ("BMD", "Bermudian dollars", "bermuda,bermudian", "dollar"),
    ("BZD", "Belize dollars", "belize,belizean", "dollar"),
    ("KYD", "Cayman Islands dollars", "cayman islands,cayman,caymanian", "dollar"),
    ("XCD", "East Caribbean dollars", "east caribbean,eastern caribbean,antigua,antigua and barbuda,dominica,grenada,grenadian,saint lucia,st lucia,saint kitts,saint kitts and nevis,st kitts,saint vincent,st vincent,anguilla,montserrat", "dollar,ec$"),
    ("AWG", "Aruban florins", "aruba,aruban", "florin"),
    ("XCG", "Caribbean guilders", "caribbean,curacao,sint maarten", "guilder"),
    ("ANG", "Netherlands Antillean guilders", "netherlands antillean,netherlands antilles", "guilder"),
    ("FKP", "Falkland Islands pounds", "falkland islands,falkland,falklands", "pound"),
    ("BHD", "Bahraini dinars", "bahrain,bahraini", "dinar"),
    ("JOD", "Jordanian dinars", "jordan,jordanian", "dinar"),
    ("IQD", "Iraqi dinars", "iraq,iraqi", "dinar"),
    ("IRR", "Iranian rials", "iran,iranian", "rial"),
    ("YER", "Yemeni rials", "yemen,yemeni", "rial"),
    ("LBP", "Lebanese pounds", "lebanon,lebanese", "pound,lira"),
    ("SYP", "Syrian pounds", "syria,syrian", "pound,lira"),
    ("AFN", "Afghan afghanis", "afghanistan,afghan", "afghani"),
    ("BDT", "Bangladeshi taka", "bangladesh,bangladeshi", "taka,৳"),
    ("LKR", "Sri Lankan rupees", "sri lanka,sri lankan", "rupee"),
    ("NPR", "Nepalese rupees", "nepal,nepalese,nepali", "rupee"),
    ("BTN", "Bhutanese ngultrum", "bhutan,bhutanese", "ngultrum"),
    ("MVR", "Maldivian rufiyaa", "maldives,maldivian", "rufiyaa"),
    ("MMK", "Myanmar kyat", "myanmar,burma,burmese", "kyat"),
    ("KHR", "Cambodian riels", "cambodia,cambodian", "riel"),
    ("LAK", "Lao kip", "laos,lao,laotian", "kip"),
    ("BND", "Brunei dollars", "brunei,bruneian", "dollar"),
    ("MOP", "Macanese patacas", "macau,macao,macanese", "pataca"),
    ("MNT", "Mongolian tugriks", "mongolia,mongolian", "tugrik,tögrög,togrog"),
    ("CNH", "Offshore Chinese yuan", "offshore chinese,offshore", "yuan,renminbi"),
    ("KZT", "Kazakhstani tenge", "kazakhstan,kazakhstani,kazakh", "tenge,₸"),
    ("KGS", "Kyrgyzstani som", "kyrgyzstan,kyrgyzstani,kyrgyz", "som"),
    ("UZS", "Uzbekistani sum", "uzbekistan,uzbekistani,uzbek", "sum,som"),
    ("TJS", "Tajikistani somoni", "tajikistan,tajikistani,tajik", "somoni"),
    ("TMT", "Turkmenistani manat", "turkmenistan,turkmenistani,turkmen", "manat,new manat"),
    ("AZN", "Azerbaijani manat", "azerbaijan,azerbaijani,azeri", "manat,₼"),
    ("GEL", "Georgian lari", "georgia,georgian", "lari,₾"),
    ("AMD", "Armenian drams", "armenia,armenian", "dram,֏"),
    ("ALL", "Albanian leke", "albania,albanian", "lek,leke"),
    ("BAM", "Bosnian convertible marks", "bosnia,bosnian,bosnia and herzegovina", "convertible mark,mark"),
    ("BGN", "Bulgarian leva", "bulgaria,bulgarian", "lev,leva"),
    ("BYN", "Belarusian rubles", "belarus,belarusian", "ruble,rouble"),
    ("HRK", "Croatian kuna", "croatian", "kuna"),
    ("ISK", "Icelandic kronur", "iceland,icelandic", "krona,kronur"),
    ("MDL", "Moldovan lei", "moldova,moldovan", "leu,lei"),
    ("MKD", "Macedonian denars", "north macedonia,macedonia,macedonian", "denar"),
    ("RSD", "Serbian dinars", "serbia,serbian", "dinar"),
    ("GIP", "Gibraltar pounds", "gibraltar", "pound"),
    ("GGP", "Guernsey pounds", "guernsey", "pound"),
    ("JEP", "Jersey pounds", "jersey", "pound"),
    ("IMP", "Isle of Man pounds", "isle of man,manx", "pound"),
    ("FOK", "Faroese kronur", "faroe islands,faroe,faroese", "krona,kronur,krone,kroner"),
    ("FJD", "Fijian dollars", "fiji,fijian", "dollar,fj$"),
    ("PGK", "Papua New Guinean kina", "papua new guinea,papua new guinean", "kina"),
    ("SBD", "Solomon Islands dollars", "solomon islands,solomon", "dollar"),
    ("VUV", "Vanuatu vatu", "vanuatu", "vatu"),
    ("WST", "Samoan tala", "samoa,samoan", "tala"),
    ("TOP", "Tongan pa'anga", "tonga,tongan", "pa'anga,paanga"),
    ("KID", "Kiribati dollars", "kiribati", "dollar"),
    ("TVD", "Tuvaluan dollars", "tuvalu,tuvaluan", "dollar"),
    ("XPF", "CFP francs", "cfp,new caledonia,new caledonian,french polynesia,french polynesian,tahiti", "franc,cfp franc"),
    ("XDR", "IMF special drawing rights", "imf", "special drawing right,sdr"),
];

/// Finds a currency by its code, symbol, name or country, such as "ghs", "₵",
/// "ghana cedis", "ghanaian cedi", "cedis" or "ghana".
pub fn find(text: &str) -> Option<&'static str> {
    let text = text.to_lowercase().replace('’', "'");
    let words: Vec<_> = text
        .split_whitespace()
        .filter(|word| !matches!(*word, "the" | "of" | "currency" | "money"))
        .map(|word| word.trim_end_matches('.'))
        .collect();
    // "of" is only left out between the money and its place, as in "cedis of Ghana".
    let kept = text.trim().trim_end_matches('.').to_string();
    [kept, words.join(" ")].iter().find_map(|text| look_up(text))
}

fn look_up(text: &str) -> Option<&'static str> {
    if text.is_empty() {
        return None;
    }
    let is = |list: &str, wanted: &str| {
        !wanted.is_empty()
            && list.split(',').any(|name| {
                name == wanted || wanted.strip_suffix('s').is_some_and(|single| single == name)
            })
    };
    let by = |matches: &dyn Fn(&Currency) -> bool| {
        CURRENCIES.iter().find(|currency| matches(currency)).map(|currency| currency.0)
    };
    by(&|(code, name, ..)| code.eq_ignore_ascii_case(text) || name.eq_ignore_ascii_case(text))
        .or_else(|| by(&|(.., money)| is(money, text)))
        .or_else(|| by(&|(_, _, places, _)| is(places, text)))
        .or_else(|| {
            // The place and the money, in either order: "ghana cedis", "peso mexican".
            text.match_indices(' ').find_map(|(at, _)| {
                let (first, last) = (&text[..at], &text[at + 1..]);
                by(&|(code, _, places, money)| {
                    let is_place = |word: &str| is(places, word) || code.eq_ignore_ascii_case(word);
                    is_place(first) && is(money, last) || is(money, first) && is_place(last)
                })
            })
        })
}

/// The name of a currency, or its code if it is not known.
pub fn name(code: &str) -> &str {
    CURRENCIES
        .iter()
        .find(|currency| currency.0 == code)
        .map_or(code, |currency| currency.1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_currency_is_found_by_each_of_its_names() {
        let codes: HashSet<_> = CURRENCIES.iter().map(|currency| currency.0).collect();
        assert_eq!(codes.len(), 166);
        for (code, name, places, money) in CURRENCIES {
            assert_eq!(find(code), Some(*code));
            assert_eq!(find(&code.to_lowercase()), Some(*code));
            assert_eq!(find(name), Some(*code), "{name}");
            for place in places.split(',') {
                for money in money.split(',') {
                    let found = find(&format!("{place} {money}s"));
                    // "cfa francs" and "chilean pesos" belong to an earlier one.
                    assert!(found.is_some(), "{place} {money}");
                    let own = places.split(',').next() == Some(place);
                    assert!(!own || found == Some(*code), "{place} {money}: {found:?}");
                }
            }
        }
    }

    #[test]
    fn finds_what_people_type() {
        for (text, code) in [
            ("ghana cedis", "GHS"),
            ("Ghanaian cedi", "GHS"),
            ("cedis of Ghana", "GHS"),
            ("ghana", "GHS"),
            ("dollars", "USD"),
            ("us dollars", "USD"),
            ("nigeria naira", "NGN"),
            ("cfa", "XOF"),
            ("pounds sterling", "GBP"),
            ("zimbabwe dollars", "ZWG"),
            ("cfa francs", "XOF"),
            ("isle of man pounds", "IMP"),
            ("dinars", "KWD"),
            ("costa rican colones", "CRC"),
        ] {
            assert_eq!(find(text), Some(code), "{text}");
        }
        for wrong in ["", "apples", "how", "use", "ghana dollars", "km"] {
            assert_eq!(find(wrong), None, "{wrong}");
        }
    }
}
