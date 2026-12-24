use num_bigint::BigInt;
use num_rational::BigRational;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Currency,
    Time,
    Distance,
    Weight,
    Speed,
    Area,
    Volume,
    Temperature,
}

// Keep parsing, display, completion and the exact conversion factor in sync.
// A [symbol] overrides the default label for the compact completion column.
// A label is always valid input, including when copied back from a result.
macro_rules! units {
    ($($name:ident($family:ident, $num:literal/$den:literal)
        = $label:literal $(=> $zh:literal)? $([$symbol:literal])? $(| $alias:literal)*;)+) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Unit { $($name,)+ }

        impl Unit {
            pub const ALL: &'static [Self] = &[$(Self::$name,)+];

            pub fn parse(s: &str) -> Option<Self> {
                // Case-fold long English names, not symbols: M is a magnitude,
                // m a metre, NM a nautical mile and nm a nanometre.
                Self::parse_exact(s).or_else(|| {
                    if (4..=32).contains(&s.len()) && s.is_ascii()
                        && s.as_bytes().iter().any(u8::is_ascii_uppercase)
                    {
                        Self::parse_exact(&s.to_ascii_lowercase())
                    } else {
                        None
                    }
                })
            }

            fn parse_exact(s: &str) -> Option<Self> {
                match s {
                    $($label $(| $zh)? $(| $symbol)? $(| $alias)* => Some(Self::$name),)+
                    _ => None,
                }
            }

            /// Static spellings, so matching a prefix doesn't rebuild a dictionary.
            pub fn aliases(self) -> &'static [&'static str] {
                match self {
                    $(Self::$name => &[$label, $($zh,)? $($symbol,)? $($alias,)*],)+
                }
            }

            /// Abbreviation used alongside the Chinese name in completions.
            pub fn symbol(self) -> &'static str {
                match self { $(Self::$name => units!(@or $label $(, $symbol)?),)+ }
            }

            pub fn family(self) -> Family {
                match self { $(Self::$name => Family::$family,)+ }
            }

            pub(crate) fn factor(self) -> BigRational {
                let (numerator, denominator): (i64, i64) = match self {
                    $(Self::$name => ($num, $den),)+
                };
                BigRational::new(BigInt::from(numerator), BigInt::from(denominator))
            }

            pub fn label(self) -> &'static str {
                match self { $(Self::$name => $label,)+ }
            }

            pub fn label_zh(self) -> &'static str {
                match self { $(Self::$name => units!(@or $label $(, $zh)?),)+ }
            }
        }
    };
    (@or $label:literal) => { $label };
    (@or $label:literal, $override:literal) => { $override };
}

units! {
    Usd(Currency, 1/1) = "$" => "美元" ["USD"] | "usd" | "美金";
    Eur(Currency, 1/1) = "€" => "欧元" ["EUR"] | "eur";
    Sek(Currency, 1/1) = "SEK" => "瑞典克朗" | "kr" | "sek";
    Gbp(Currency, 1/1) = "GBP" => "英镑" | "gbp";
    Yuan(Currency, 1/1) = "元" ["CNY"] | "￥" | "¥" | "RMB" | "cny" | "rmb" | "yuan" | "人民币" | "块" | "圆";
    QianYuan(Currency, 1_000/1) = "千元" ["CNY1k"] | "cny1k";
    WanYuan(Currency, 10_000/1) = "万元" ["CNY10k"] | "cny10k";
    YiYuan(Currency, 100_000_000/1) = "亿元" ["CNY100M"] | "cny100m";
    Jiao(Currency, 1/10) = "角" ["jiao"] | "毛";
    Fen(Currency, 1/100) = "分" ["fen"] | "分钱";

    // Temperature factors describe *intervals* in kelvins. Absolute readings
    // also require the corresponding zero point; see Unit::absolute_zero.
    Celsius(Temperature, 1/1) = "°C" => "摄氏度" | "℃" | "°c" | "摄氏" | "degC" | "degc" | "celsius" | "centigrade" | "degree celsius" | "degrees celsius";
    Fahrenheit(Temperature, 5/9) = "°F" => "华氏度" | "℉" | "°f" | "华氏" | "degF" | "degf" | "fahrenheit" | "degree fahrenheit" | "degrees fahrenheit";
    Kelvin(Temperature, 1/1) = "K" => "开尔文" | "K" | "开氏度" | "开尔文度" | "kelvin" | "kelvins";

    // Fixed durations in seconds; a month retains Facit's 30-day convention.
    Year(Time, 31_536_000/1) = "years" => "年" ["yr"] | "year" | "yrs";
    Month(Time, 2_592_000/1) = "months" => "月" ["mo"] | "month" | "个月";
    Week(Time, 604_800/1) = "weeks" => "周" ["wk"] | "week" | "星期";
    Day(Time, 86_400/1) = "days" => "天" ["day"] | "日";
    Hour(Time, 3_600/1) = "hours" => "小时" ["h"] | "hr" | "hrs" | "hour" | "时";
    Minute(Time, 60/1) = "minutes" => "分钟" ["min"] | "mins" | "minute";
    Second(Time, 1/1) = "seconds" => "秒" ["s"] | "sec" | "secs" | "second" | "秒钟";
    Millisecond(Time, 1/1_000) = "ms" => "毫秒" | "millisecond" | "milliseconds";
    Microsecond(Time, 1/1_000_000) = "μs" => "微秒" | "µs" | "us" | "microsecond" | "microseconds";
    Nanosecond(Time, 1/1_000_000_000) = "ns" => "纳秒" | "nanosecond" | "nanoseconds";

    // Lengths in metres. The international inch is exactly 25.4 mm.
    Kilometer(Distance, 1_000/1) = "km" => "公里" | "kilometer" | "kilometers" | "kilometre" | "kilometres" | "千米" | "KM";
    Hectometer(Distance, 100/1) = "hm" => "百米" | "公引" | "hectometer" | "hectometers" | "hectometre" | "hectometres";
    Decameter(Distance, 10/1) = "dam" => "十米" | "公丈" | "decameter" | "decameters" | "decametre" | "decametres";
    Meter(Distance, 1/1) = "m" => "米" | "meter" | "meters" | "metre" | "metres" | "公尺";
    Decimeter(Distance, 1/10) = "dm" => "分米" | "decimeter" | "decimeters" | "decimetre" | "decimetres";
    Centimeter(Distance, 1/100) = "cm" => "厘米" | "centimeter" | "centimeters" | "centimetre" | "centimetres" | "公分" | "CM";
    Millimeter(Distance, 1/1_000) = "mm" => "毫米" | "millimeter" | "millimeters" | "millimetre" | "millimetres" | "MM";
    Micrometer(Distance, 1/1_000_000) = "μm" => "微米" | "µm" | "um" | "micron" | "microns" | "micrometer" | "micrometers" | "micrometre" | "micrometres";
    Nanometer(Distance, 1/1_000_000_000) = "nm" => "纳米" | "nanometer" | "nanometers" | "nanometre" | "nanometres";
    Angstrom(Distance, 1/10_000_000_000) = "Å" => "埃" | "angstrom" | "angstroms";
    Picometer(Distance, 1/1_000_000_000_000) = "pm" => "皮米" | "picometer" | "picometers" | "picometre" | "picometres";
    NauticalMile(Distance, 1_852/1) = "nmi" => "海里" | "NM" | "NMI" | "海浬" | "浬" | "nauticalmile" | "nauticalmiles" | "nautical_mile" | "nautical_miles" | "nautical mile" | "nautical miles";
    Mile(Distance, 201_168/125) = "mi" => "英里" | "mile" | "miles" | "英哩";
    Furlong(Distance, 25_146/125) = "fur" => "弗隆" | "furlong" | "furlongs";
    Fathom(Distance, 1_143/625) = "ftm" => "英寻" | "fathom" | "fathoms";
    Yard(Distance, 1_143/1_250) = "yd" => "码" | "英码" | "yds" | "yard" | "yards";
    Foot(Distance, 381/1_250) = "ft" => "英尺" | "foot" | "feet" | "呎";
    Inch(Distance, 127/5_000) = "in" => "英寸" | "inch" | "inches" | "吋";
    Mil(Distance, 127/5_000_000) = "mil" => "密耳" | "mils" | "thou";
    Li(Distance, 500/1) = "里" ["li"] | "市里";
    Zhang(Distance, 10/3) = "丈" ["zhang"] | "市丈";
    Chi(Distance, 1/3) = "尺" ["chi"] | "市尺";
    Cun(Distance, 1/30) = "寸" ["cun"] | "市寸";
    ShiFen(Distance, 1/300) = "市分" ["shifen"];
    ShiLi(Distance, 1/3_000) = "市厘" ["shili"];
    Au(Distance, 149_597_870_700/1) = "au" => "天文单位" | "AU" | "astronomical unit" | "astronomical units";
    LightYear(Distance, 9_460_730_472_580_800/1) = "ly" => "光年" | "lightyear" | "lightyears" | "light year" | "light years";

    // Weights in grams.
    Kilogram(Weight, 1_000/1) = "kg" => "千克" | "kilogram" | "kilograms" | "公斤" | "KG";
    Gram(Weight, 1/1) = "g" => "克" | "gram" | "grams";
    Milligram(Weight, 1/1_000) = "mg" => "毫克" | "milligram" | "milligrams";
    Microgram(Weight, 1/1_000_000) = "μg" => "微克" | "µg" | "ug" | "mcg" | "microgram" | "micrograms";
    Carat(Weight, 1/5) = "ct" => "克拉" | "carat" | "carats";
    Pound(Weight, 45_359_237/100_000) = "lbs" => "磅" ["lb"] | "pound" | "pounds";
    Ounce(Weight, 45_359_237/1_600_000) = "oz" => "盎司" | "ounce" | "ounces";
    Stone(Weight, 317_514_659/50_000) = "st" => "英石" | "stone" | "stones";
    Jin(Weight, 500/1) = "斤" ["jin"] | "市斤";
    Liang(Weight, 50/1) = "两" ["liang"] | "市两";
    Qian(Weight, 5/1) = "钱" ["qian"] | "市钱";
    Dan(Weight, 50_000/1) = "担" ["dan"] | "市担";
    Tonne(Weight, 1_000_000/1) = "tonnes" => "吨" ["mt"] | "tonne" | "公吨" | "metric ton" | "metric tons";

    // Speeds in metres per second.
    Kmh(Speed, 5/18) = "km/h" => "公里/小时" | "km/hr" | "kph" | "kmh" | "公里/时" | "千米/小时" | "千米/时" | "公里每小时" | "千米每小时" | "公里/h" | "千米/h" | "km/小时" | "km/时";
    Mps(Speed, 1/1) = "m/s" => "米/秒" | "mps" | "米每秒" | "m/秒" | "米/s";
    Mph(Speed, 1_397/3_125) = "mph" => "英里/小时" | "英里每小时" | "mi/h" | "mi/hr" | "mi/小时" | "英里/h";
    Knot(Speed, 463/900) = "kn" => "节" | "kt" | "kts" | "knot" | "knots" | "nmi/h" | "海里/小时" | "海里每小时" | "海里/h" | "nmi/小时";
    FeetPerSecond(Speed, 381/1_250) = "ft/s" => "英尺/秒" | "英尺每秒" | "ft/秒" | "英尺/s";
    KilometerPerSecond(Speed, 1_000/1) = "km/s" => "千米/秒" | "公里/秒" | "公里每秒" | "千米每秒" | "千米/s" | "公里/s" | "km/秒";

    // Areas in square metres.
    SquareMeter(Area, 1/1) = "m²" => "平方米" | "平米" | "m2" | "sqm" | "square meter" | "square meters" | "square metre" | "square metres";
    SquareKilometer(Area, 1_000_000/1) = "km²" => "平方公里" | "平方千米" | "km2" | "sqkm" | "square kilometer" | "square kilometers" | "square kilometre" | "square kilometres";
    SquareDecimeter(Area, 1/100) = "dm²" => "平方分米" | "dm2";
    SquareCentimeter(Area, 1/10_000) = "cm²" => "平方厘米" | "cm2";
    SquareMillimeter(Area, 1/1_000_000) = "mm²" => "平方毫米" | "mm2";
    SquareFoot(Area, 145_161/1_562_500) = "ft²" => "平方英尺" | "ft2" | "sqft" | "square foot" | "square feet";
    SquareInch(Area, 16_129/25_000_000) = "in²" => "平方英寸" | "in2" | "sqin" | "square inch" | "square inches";
    SquareYard(Area, 1_306_449/1_562_500) = "yd²" => "平方码" | "yd2" | "sqyd" | "square yard" | "square yards";
    SquareMile(Area, 40_468_564_224/15_625) = "mi²" => "平方英里" | "mi2" | "sqmi" | "square mile" | "square miles";
    Hectare(Area, 10_000/1) = "ha" => "公顷" | "hm²" | "hm2" | "hectare" | "hectares";
    Acre(Area, 316_160_658/78_125) = "acre" => "英亩" ["ac"] | "acres";
    Mu(Area, 2_000/3) = "亩" ["mu"] | "市亩";

    // Volumes in cubic metres. Unqualified gallons and fluid ounces use US liquid measures.
    CubicMeter(Volume, 1/1) = "m³" => "立方米" | "m3" | "方" | "立方" | "cubic meter" | "cubic meters" | "cubic metre" | "cubic metres";
    Liter(Volume, 1/1_000) = "L" => "升" | "l" | "公升" | "dm³" | "dm3" | "立方分米" | "liter" | "liters" | "litre" | "litres";
    Deciliter(Volume, 1/10_000) = "dL" => "分升" | "dl" | "deciliter" | "deciliters" | "decilitre" | "decilitres";
    Centiliter(Volume, 1/100_000) = "cL" => "厘升" | "cl" | "centiliter" | "centiliters" | "centilitre" | "centilitres";
    Milliliter(Volume, 1/1_000_000) = "mL" => "毫升" | "ml" | "cm³" | "cm3" | "cc" | "立方厘米" | "milliliter" | "milliliters" | "millilitre" | "millilitres";
    Microliter(Volume, 1/1_000_000_000) = "μL" => "微升" | "µL" | "uL" | "ul" | "mm³" | "mm3" | "立方毫米" | "microliter" | "microliters" | "microlitre" | "microlitres";
    CubicFoot(Volume, 55_306_341/1_953_125_000) = "ft³" => "立方英尺" | "ft3" | "cuft" | "cubic foot" | "cubic feet";
    CubicInch(Volume, 2_048_383/125_000_000_000) = "in³" => "立方英寸" | "in3" | "cuin" | "cubic inch" | "cubic inches";
    CubicYard(Volume, 1_493_271_207/1_953_125_000) = "yd³" => "立方码" | "yd3" | "cuyd" | "cubic yard" | "cubic yards";
    UsGallon(Volume, 473_176_473/125_000_000_000) = "gal" => "美制加仑" | "加仑" | "美加仑" | "gallon" | "gallons" | "usgal" | "us gallon" | "us gallons";
    ImperialGallon(Volume, 454_609/100_000_000) = "impgal" => "英制加仑" | "英加仑" | "ukgal" | "imperial gallon" | "imperial gallons";
    FluidOunce(Volume, 473_176_473/16_000_000_000_000) = "floz" => "美制液盎司" | "液盎司" | "fl oz" | "fluid ounce" | "fluid ounces";
    UsPint(Volume, 473_176_473/1_000_000_000_000) = "pt" => "美制品脱" | "品脱" | "pint" | "pints";
    UsQuart(Volume, 473_176_473/500_000_000_000) = "qt" => "美制夸脱" | "夸脱" | "quart" | "quarts";
}

impl Unit {
    /// Search keys only, never parser aliases. The first pair spells the
    /// displayed name; subsequent pairs cover common Chinese alternatives.
    pub(crate) fn pinyin(self) -> &'static [(&'static str, &'static str)] {
        use Unit::*;
        match self {
            Usd => &[("meiyuan", "my"), ("meijin", "mj")],
            Eur => &[("ouyuan", "oy")],
            Sek => &[("ruidiankelang", "rdkl")],
            Gbp => &[("yingbang", "yb")],
            Yuan => &[("yuan", "y"), ("renminbi", "rmb"), ("kuai", "k")],
            QianYuan => &[("qianyuan", "qy")],
            WanYuan => &[("wanyuan", "wy")],
            YiYuan => &[("yiyuan", "yy")],
            Jiao => &[("jiao", "j"), ("mao", "m")],
            Fen => &[("fen", "f"), ("fenqian", "fq")],
            Celsius => &[("sheshidu", "ssd"), ("sheshi", "ss")],
            Fahrenheit => &[("huashidu", "hsd"), ("huashi", "hs")],
            Kelvin => &[
                ("kaierwen", "kew"),
                ("kaishidu", "ksd"),
                ("kaierwendu", "kewd"),
            ],
            Year => &[("nian", "n")],
            Month => &[("yue", "y"), ("geyue", "gy")],
            Week => &[("zhou", "z"), ("xingqi", "xq")],
            Day => &[("tian", "t"), ("ri", "r")],
            Hour => &[("xiaoshi", "xs"), ("shi", "s")],
            Minute => &[("fenzhong", "fz")],
            Second => &[("miao", "m"), ("miaozhong", "mz")],
            Millisecond => &[("haomiao", "hm")],
            Microsecond => &[("weimiao", "wm")],
            Nanosecond => &[("namiao", "nm")],
            Kilometer => &[("gongli", "gl"), ("qianmi", "qm")],
            Hectometer => &[("baimi", "bm"), ("gongyin", "gy")],
            Decameter => &[("shimi", "sm"), ("gongzhang", "gz")],
            Meter => &[("mi", "m"), ("gongchi", "gc")],
            Decimeter => &[("fenmi", "fm")],
            Centimeter => &[("limi", "lm"), ("gongfen", "gf")],
            Millimeter => &[("haomi", "hm")],
            Micrometer => &[("weimi", "wm")],
            Nanometer => &[("nami", "nm")],
            Angstrom => &[("ai", "a")],
            Picometer => &[("pimi", "pm")],
            NauticalMile => &[("haili", "hl"), ("li", "l")],
            Mile => &[("yingli", "yl")],
            Furlong => &[("fulong", "fl")],
            Fathom => &[("yingxun", "yx")],
            Yard => &[("ma", "m"), ("yingma", "ym")],
            Foot => &[("yingchi", "yc")],
            Inch => &[("yingcun", "yc")],
            Mil => &[("mier", "me")],
            Li => &[("li", "l"), ("shili", "sl")],
            Zhang => &[("zhang", "z"), ("shizhang", "sz")],
            Chi => &[("chi", "c"), ("shichi", "sc")],
            Cun => &[("cun", "c"), ("shicun", "sc")],
            ShiFen => &[("shifen", "sf")],
            ShiLi => &[("shili", "sl")],
            Au => &[("tianwendanwei", "twdw")],
            LightYear => &[("guangnian", "gn")],
            Kilogram => &[("qianke", "qk"), ("gongjin", "gj")],
            Gram => &[("ke", "k")],
            Milligram => &[("haoke", "hk")],
            Microgram => &[("weike", "wk")],
            Carat => &[("kela", "kl")],
            Pound => &[("bang", "b")],
            Ounce => &[("angsi", "as")],
            Stone => &[("yingshi", "ys")],
            Jin => &[("jin", "j"), ("shijin", "sj")],
            Liang => &[("liang", "l"), ("shiliang", "sl")],
            Qian => &[("qian", "q"), ("shiqian", "sq")],
            Dan => &[("dan", "d"), ("shidan", "sd")],
            Tonne => &[("dun", "d"), ("gongdun", "gd")],
            Kmh => &[
                ("gonglixiaoshi", "glxs"),
                ("qianmixiaoshi", "qmxs"),
                ("gonglimeixiaoshi", "glmxs"),
                ("qianmimeixiaoshi", "qmmxs"),
                ("gonglishi", "gls"),
                ("qianmishi", "qms"),
            ],
            Mps => &[("mimiao", "mm"), ("mimeimiao", "mmm")],
            Mph => &[("yinglixiaoshi", "ylxs"), ("yinglimeixiaoshi", "ylmxs")],
            Knot => &[
                ("jie", "j"),
                ("hailixiaoshi", "hlxs"),
                ("hailimeixiaoshi", "hlmxs"),
            ],
            FeetPerSecond => &[("yingchimiao", "ycm"), ("yingchimeimiao", "ycmm")],
            KilometerPerSecond => &[
                ("qianmimiao", "qmm"),
                ("gonglimiao", "glm"),
                ("qianmimeimiao", "qmmm"),
                ("gonglimeimiao", "glmm"),
            ],
            SquareMeter => &[("pingfangmi", "pfm"), ("pingmi", "pm")],
            SquareKilometer => &[("pingfanggongli", "pfgl"), ("pingfangqianmi", "pfqm")],
            SquareDecimeter => &[("pingfangfenmi", "pffm")],
            SquareCentimeter => &[("pingfanglimi", "pflm")],
            SquareMillimeter => &[("pingfanghaomi", "pfhm")],
            SquareFoot => &[("pingfangyingchi", "pfyc")],
            SquareInch => &[("pingfangyingcun", "pfyc")],
            SquareYard => &[("pingfangma", "pfm")],
            SquareMile => &[("pingfangyingli", "pfyl")],
            Hectare => &[("gongqing", "gq")],
            Acre => &[("yingmu", "ym")],
            Mu => &[("mu", "m"), ("shimu", "sm")],
            CubicMeter => &[("lifangmi", "lfm"), ("lifang", "lf"), ("fang", "f")],
            Liter => &[("sheng", "s"), ("gongsheng", "gs"), ("lifangfenmi", "lffm")],
            Deciliter => &[("fensheng", "fs")],
            Centiliter => &[("lisheng", "ls")],
            Milliliter => &[("haosheng", "hs"), ("lifanglimi", "lflm")],
            Microliter => &[("weisheng", "ws"), ("lifanghaomi", "lfhm")],
            CubicFoot => &[("lifangyingchi", "lfyc")],
            CubicInch => &[("lifangyingcun", "lfyc")],
            CubicYard => &[("lifangma", "lfm")],
            UsGallon => &[
                ("meizhijialun", "mzjl"),
                ("jialun", "jl"),
                ("meijialun", "mjl"),
            ],
            ImperialGallon => &[("yingzhijialun", "yzjl"), ("yingjialun", "yjl")],
            FluidOunce => &[("meizhiyeangsi", "mzyas"), ("yeangsi", "yas")],
            UsPint => &[("meizhipintuo", "mzpt"), ("pintuo", "pt")],
            UsQuart => &[("meizhikuatuo", "mzkt"), ("kuatuo", "kt")],
        }
    }

    /// Pick a practical first destination when opening the conversion window.
    pub fn default_target(self) -> Option<Self> {
        use Unit::*;
        match self {
            Year | Month | Week => Some(Day),
            Hour | Second => Some(Minute),
            Millisecond | Microsecond | Nanosecond => Some(Second),
            NauticalMile | Mile => Some(Kilometer),
            Inch => Some(Centimeter),
            Micrometer => Some(Millimeter),
            Nanometer | Angstrom | Picometer => Some(Micrometer),
            Milligram => Some(Gram),
            Microgram => Some(Milligram),
            SquareMeter => Some(Hectare),
            Microliter => Some(Milliliter),
            _ => self.common_targets().iter().copied().find(|&u| u != self),
        }
    }

    /// Secondary ordering only: rarely used compatible units stay searchable.
    pub(crate) fn common_targets(self) -> &'static [Self] {
        use Unit::*;
        match self.family() {
            Family::Currency if !self.is_cny() => &[],
            Family::Currency => &[Yuan, WanYuan, YiYuan, QianYuan, Jiao, Fen],
            Family::Temperature => &[Celsius, Fahrenheit, Kelvin],
            Family::Time => &[Hour, Minute, Second, Day, Millisecond, Week, Month, Year],
            Family::Distance => &[
                Meter,
                Kilometer,
                Centimeter,
                Millimeter,
                Mile,
                Foot,
                Inch,
                NauticalMile,
                Yard,
                Decimeter,
            ],
            Family::Weight => &[Kilogram, Gram, Jin, Pound, Tonne, Milligram, Ounce, Liang],
            Family::Speed => &[Kmh, Mps, Mph, Knot, FeetPerSecond, KilometerPerSecond],
            Family::Area => &[
                SquareMeter,
                SquareKilometer,
                Mu,
                Hectare,
                SquareCentimeter,
                SquareFoot,
                Acre,
            ],
            Family::Volume => &[
                Liter,
                Milliliter,
                CubicMeter,
                UsGallon,
                ImperialGallon,
                CubicFoot,
            ],
        }
    }

    pub fn is_cny(self) -> bool {
        matches!(
            self,
            Self::Yuan | Self::QianYuan | Self::WanYuan | Self::YiYuan | Self::Jiao | Self::Fen
        )
    }

    /// Absolute zero in the indicated scale (exact, never rounded).
    pub(crate) fn absolute_zero(self) -> BigRational {
        let hundredths: i32 = match self {
            Self::Celsius => -27_315,
            Self::Fahrenheit => -45_967,
            Self::Kelvin => 0,
            _ => unreachable!("absolute zero applies only to temperatures"),
        };
        BigRational::new(hundredths.into(), 100.into())
    }

    /// Implicit unit for a bare number added to this quantity.
    pub fn base_unit(self) -> Self {
        match self.family() {
            Family::Currency if self.is_cny() => Self::Yuan,
            Family::Currency => self,
            Family::Time => Self::Second,
            Family::Distance => Self::Meter,
            Family::Weight => Self::Gram,
            Family::Speed => Self::Mps,
            Family::Area => Self::SquareMeter,
            Family::Volume => Self::CubicMeter,
            Family::Temperature => Self::Kelvin,
        }
    }

    /// Display a mixed sum in the explicit unit, except for CNY totals
    /// where the consistent convention is to show yuan.
    pub(crate) fn mixed_unit(self) -> Self {
        if self.is_cny() { Self::Yuan } else { self }
    }

    pub fn compatible(self, other: Self) -> bool {
        self.family() == other.family()
            && (self.family() != Family::Currency
                || self == other
                || (self.is_cny() && other.is_cny()))
    }
}

#[cfg(test)]
mod tests {
    use super::Unit;
    use crate::engine::{LineResult, evaluate_document};
    use num_traits::One;
    use std::collections::HashSet;

    #[test]
    fn bare_addends_match_explicit_base_quantities_for_linear_units() {
        let evaluate = |input: &str| match evaluate_document(input).pop().unwrap() {
            LineResult::Value(value) => value,
            result => panic!("{input}: {result:?}"),
        };
        for &unit in Unit::ALL {
            let base = unit.base_unit();
            assert!(unit.compatible(base), "{unit:?}");
            assert!(base.factor().is_one(), "{unit:?}");
            // Temperature *intervals* are distinct from absolute readings.
            if base == Unit::Kelvin {
                continue;
            }
            let quantity = format!("3 {}", unit.symbol());
            let plain = format!("2 {}", base.symbol());
            let target = if unit.is_cny() { Unit::Yuan } else { unit };
            for (mixed, explicit) in [
                (format!("{quantity}+2"), format!("{quantity}+{plain}")),
                (format!("2-{quantity}"), format!("{plain}-{quantity}")),
            ] {
                let expected = evaluate(&explicit).convert(target).unwrap();
                assert_eq!(evaluate(&mixed), expected, "{mixed}");
            }
        }
    }

    #[test]
    fn completion_aliases_are_unique_and_parseable() {
        let mut seen = HashSet::new();
        for &unit in Unit::ALL {
            let aliases = unit.aliases();
            for name in [unit.label(), unit.label_zh(), unit.symbol()] {
                assert!(aliases.contains(&name), "{unit:?}: {name}");
            }
            assert_ne!(unit.symbol(), unit.label_zh());
            for &alias in aliases {
                assert!(seen.insert(alias), "duplicate spelling: {alias}");
                assert_eq!(Unit::parse(alias), Some(unit), "{alias}");
            }
        }
    }

    #[test]
    fn compact_completion_symbols_work_directly_after_a_number() {
        for &unit in Unit::ALL {
            let input = format!("1{}", unit.symbol());
            let result = evaluate_document(&input);
            assert!(
                matches!(&result[0], LineResult::Value(v) if v.unit == Some(unit)),
                "{input}: {result:?}"
            );
        }
    }
}
