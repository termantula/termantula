// `Intl`: formatting numbers, dates, plurals, relative times and lists,
// comparing strings, and splitting text, the way the page's language does.
// See https://tc39.es/ecma402/
//
// QuickJS has no Intl, and pages call `toLocaleString` and
// `Intl.NumberFormat` to show prices, dates and counts. This is a small
// Intl of our own: the words (month names, "ago", "and"...) are English
// in every locale, but each locale keeps its own separators, date order,
// currency placement and plural rules. docs/SUPPORT.md lists what differs
// from browsers, which carry the whole of the Unicode locale data.
//
// This is a function: the browser calls it with what the DOM script gave
// it (see dom.js). It needs nothing from it, but it is loaded like the
// other modules.
(() => {
    "use strict";

    // ---- Locales -------------------------------------------------------

    // The browser's language: navigator.js says the same.
    const DEFAULT_LOCALE = "en-US";

    // A BCP 47 language tag: language, script, region, variants, then
    // extensions (`-u-...`) and private use (`-x-...`).
    // See https://www.rfc-editor.org/rfc/rfc5646#section-2.1
    const TAG = /^([a-z]{2,3}|[a-z]{5,8})(?:-([a-z]{4}))?(?:-([a-z]{2}|\d{3}))?((?:-(?:[a-z\d]{5,8}|\d[a-z\d]{3}))*)((?:-[a-wyz\d](?:-[a-z\d]{2,8})+)*)(?:-x(?:-[a-z\d]{1,8})+)?$/i;

    // A tag split into its parts, written the canonical way ("en-Latn-US"),
    // or a RangeError if it isn't one.
    const parseTag = (tag) => {
        if (typeof tag !== "string" && (tag === null || typeof tag !== "object")) {
            throw new TypeError("Language ID should be string or object.");
        }
        const text = String(tag);
        const match = TAG.exec(text);
        if (!match) throw new RangeError(`Incorrect locale information provided`);
        const language = match[1].toLowerCase();
        const script = match[2] ? match[2][0].toUpperCase() + match[2].slice(1).toLowerCase() : undefined;
        const region = match[3] ? match[3].toUpperCase() : undefined;
        const variants = match[4] ? match[4].slice(1).toLowerCase().split("-") : [];
        // The Unicode extension's keywords: `-u-hc-h23-nu-latn` gives
        // { hc: "h23", nu: "latn" }.
        const keywords = {};
        const extensions = match[5].toLowerCase();
        const unicode = /(?:^|-)u((?:-[a-z\d]{2,8})+)/.exec(extensions);
        if (unicode) {
            let key = null;
            for (const subtag of unicode[1].slice(1).split("-")) {
                if (subtag.length === 2 && /^[a-z\d][a-z]$/.test(subtag)) {
                    key = subtag;
                    keywords[key] = "";
                } else if (key !== null) {
                    keywords[key] = keywords[key] ? `${keywords[key]}-${subtag}` : subtag;
                }
            }
        }
        return { language, script, region, variants, keywords };
    };

    // The base of a parsed tag, without extensions: "en-US".
    const baseName = ({ language, script, region, variants }) =>
        [language, script, region, ...variants].filter((part) => part).join("-");

    // The tags `locales` asks for, canonical, without repeats.
    // See https://tc39.es/ecma402/#sec-canonicalizelocalelist
    const canonicalLocales = (locales) => {
        if (locales === undefined) return [];
        const list = typeof locales === "string" || locales instanceof Locale
            ? [locales]
            : Array.from(Object(locales));
        const seen = [];
        for (const tag of list) {
            const parsed = parseTag(tag);
            const keywords = Object.entries(parsed.keywords)
                .map(([key, value]) => value && value !== "true" ? `${key}-${value}` : key);
            const text = baseName(parsed) + (keywords.length ? `-u-${keywords.join("-")}` : "");
            if (!seen.includes(text)) seen.push(text);
        }
        return seen;
    };

    // The locale a formatter uses: the first one asked for (any language is
    // "supported", in English words), or the browser's.
    const resolveLocale = (locales) => {
        const list = canonicalLocales(locales);
        const parsed = parseTag(list.length ? list[0] : DEFAULT_LOCALE);
        return { ...parsed, tag: baseName(parsed) };
    };

    // The region a language is most likely spoken in, for its currency and
    // number conventions when the tag names none.
    const LIKELY_REGIONS = {
        en: "US", de: "DE", fr: "FR", es: "ES", it: "IT", pt: "BR", nl: "NL",
        ru: "RU", uk: "UA", pl: "PL", cs: "CZ", sk: "SK", sv: "SE", nb: "NO",
        no: "NO", da: "DK", fi: "FI", ja: "JP", zh: "CN", ko: "KR", tr: "TR",
        ar: "EG", he: "IL", hi: "IN", th: "TH", vi: "VN", id: "ID", el: "GR",
        hu: "HU", ro: "RO", bg: "BG", hr: "HR", sl: "SI", sr: "RS", lt: "LT",
        lv: "LV", et: "EE", ca: "ES", ms: "MY", fa: "IR", bn: "BD",
    };
    const LIKELY_SCRIPTS = {
        ru: "Cyrl", uk: "Cyrl", bg: "Cyrl", sr: "Cyrl", el: "Grek", ja: "Jpan",
        zh: "Hans", ko: "Kore", ar: "Arab", fa: "Arab", he: "Hebr", hi: "Deva",
        th: "Thai", bn: "Beng",
    };
    const regionOf = (locale) => locale.region || LIKELY_REGIONS[locale.language] || "US";

    // Reads an option: undefined gives `fallback`; anything else must be
    // one of `allowed` (when given).
    const getOption = (options, name, allowed, fallback) => {
        const value = options[name];
        if (value === undefined) return fallback;
        const text = typeof fallback === "boolean" ? Boolean(value) : String(value);
        if (allowed && !allowed.includes(text)) {
            throw new RangeError(`Value ${text} out of range for Intl options property ${name}`);
        }
        return text;
    };

    // Reads a whole-number option between `low` and `high`.
    const getNumberOption = (options, name, low, high, fallback) => {
        const value = options[name];
        if (value === undefined) return fallback;
        const number = Number(value);
        if (!(number >= low && number <= high)) {
            throw new RangeError(`${name} value is out of range.`);
        }
        return Math.floor(number);
    };

    // An options argument as an object to read from.
    const toOptions = (options) => {
        if (options === undefined) return Object.create(null);
        if (options === null) throw new TypeError("Cannot convert null to object");
        return Object(options);
    };

    // Gives a class's objects the `[object Intl.X]` tag.
    const tag = (target, name) =>
        Object.defineProperty(target.prototype, Symbol.toStringTag, { value: name, configurable: true });

    // Each formatter's settings, kept away from the page.
    const settings = new WeakMap();
    const settingsOf = (object, kind) => {
        const found = settings.get(object);
        if (!found || found.kind !== kind) {
            throw new TypeError(`Method Intl.${kind} called on incompatible receiver`);
        }
        return found;
    };

    // ---- Numbers: the locale data ---------------------------------------

    const NBSP = "\u00a0";
    const NNBSP = "\u202f";

    // How a language writes numbers: its group and decimal separators,
    // whether a percent sign and currency are set apart by a space, and
    // where the currency goes.
    // See https://cldr.unicode.org/translation/number-currency-formats
    const DOT_COMMA = ["de", "es", "it", "nl", "pt", "id", "tr", "da", "el", "ro", "hr", "sl", "sr", "vi", "ca"];
    const SPACE_COMMA = ["fr", "ru", "uk", "pl", "cs", "sk", "fi", "sv", "nb", "no", "bg", "hu", "lt", "lv", "et"];
    const PERCENT_SPACED = ["de", "fr", "es", "ru", "uk", "pl", "cs", "sk", "fi", "sv", "nb", "no", "da", "bg", "hu", "lt", "lv", "et", "ca"];
    const CURRENCY_AFTER = ["de", "fr", "es", "it", "ru", "uk", "pl", "cs", "sk", "fi", "sv", "nb", "no", "da", "bg", "hu", "ro", "el", "lt", "lv", "et", "hr", "sl", "sr", "vi", "ca"];
    const CURRENCY_SPACED_BEFORE = ["nl"];
    const LATIN_AMERICA = ["MX", "US", "419", "AR", "CO", "CL", "PE", "VE", "GT", "CU", "DO", "HN", "SV", "NI", "CR", "PA", "PR"];

    const numberSymbols = (locale) => {
        const { language, region } = locale;
        let group = ",";
        let decimal = ".";
        if (DOT_COMMA.includes(language)) [group, decimal] = [".", ","];
        if (SPACE_COMMA.includes(language)) [group, decimal] = [language === "fr" ? NNBSP : NBSP, ","];
        if (language === "es" && LATIN_AMERICA.includes(region) && region !== "AR") [group, decimal] = [",", "."];
        if (language === "pt" && region === "PT") [group, decimal] = [NBSP, ","];
        if (region === "CH" && language !== "fr") [group, decimal] = ["\u2019", "."];
        let percentSpace = PERCENT_SPACED.includes(language) ? NBSP : "";
        if (language === "es" && LATIN_AMERICA.includes(region)) percentSpace = "";
        let currency = "before";
        if (CURRENCY_AFTER.includes(language)) currency = "after";
        if (language === "es" && LATIN_AMERICA.includes(region)) currency = "before";
        if (CURRENCY_SPACED_BEFORE.includes(language) || (language === "pt" && region !== "PT")
            || (language === "de" && (region === "CH" || region === "AT"))) {
            currency = "spaced";
        }
        if (language === "pt" && region === "PT") currency = "after";
        // Spanish and Polish group only from five digits: "1234", "12.345".
        const minimumGrouping = language === "es" || language === "pl" || (language === "pt" && region === "PT") ? 2 : 1;
        // India groups by twos above the thousands: 12,34,567.
        const indian = region === "IN";
        return { group, decimal, percentSpace, currency, minimumGrouping, indian };
    };

    // The digits a currency is shown with, where it isn't two.
    // See https://www.iso.org/iso-4217-currency-codes.html
    const CURRENCY_DIGITS = {
        JPY: 0, KRW: 0, VND: 0, CLP: 0, ISK: 0, PYG: 0, UGX: 0, XAF: 0, XOF: 0,
        BHD: 3, KWD: 3, JOD: 3, OMR: 3, TND: 3, IQD: 0, LYD: 3,
    };

    // A currency's symbol in English, its narrow symbol, and its name
    // (singular, plural).
    const CURRENCIES = {
        USD: ["$", "$", "US dollar", "US dollars"],
        EUR: ["€", "€", "euro", "euros"],
        GBP: ["£", "£", "British pound", "British pounds"],
        JPY: ["¥", "¥", "Japanese yen", "Japanese yen"],
        CNY: ["CN¥", "¥", "Chinese yuan", "Chinese yuan"],
        INR: ["₹", "₹", "Indian rupee", "Indian rupees"],
        KRW: ["₩", "₩", "South Korean won", "South Korean won"],
        CAD: ["CA$", "$", "Canadian dollar", "Canadian dollars"],
        AUD: ["A$", "$", "Australian dollar", "Australian dollars"],
        NZD: ["NZ$", "$", "New Zealand dollar", "New Zealand dollars"],
        MXN: ["MX$", "$", "Mexican peso", "Mexican pesos"],
        BRL: ["R$", "R$", "Brazilian real", "Brazilian reals"],
        HKD: ["HK$", "$", "Hong Kong dollar", "Hong Kong dollars"],
        TWD: ["NT$", "$", "New Taiwan dollar", "New Taiwan dollars"],
        SGD: ["SGD", "$", "Singapore dollar", "Singapore dollars"],
        CHF: ["CHF", "CHF", "Swiss franc", "Swiss francs"],
        SEK: ["SEK", "kr", "Swedish krona", "Swedish kronor"],
        NOK: ["NOK", "kr", "Norwegian krone", "Norwegian kroner"],
        DKK: ["DKK", "kr", "Danish krone", "Danish kroner"],
        PLN: ["PLN", "zł", "Polish zloty", "Polish zlotys"],
        CZK: ["CZK", "Kč", "Czech koruna", "Czech korunas"],
        HUF: ["HUF", "Ft", "Hungarian forint", "Hungarian forints"],
        RUB: ["RUB", "₽", "Russian ruble", "Russian rubles"],
        UAH: ["UAH", "₴", "Ukrainian hryvnia", "Ukrainian hryvnias"],
        TRY: ["TRY", "₺", "Turkish lira", "Turkish lira"],
        ZAR: ["ZAR", "R", "South African rand", "South African rand"],
        ILS: ["₪", "₪", "Israeli new shekel", "Israeli new shekels"],
        THB: ["THB", "฿", "Thai baht", "Thai baht"],
        PHP: ["₱", "₱", "Philippine peso", "Philippine pesos"],
        VND: ["₫", "₫", "Vietnamese dong", "Vietnamese dong"],
        IDR: ["IDR", "Rp", "Indonesian rupiah", "Indonesian rupiahs"],
        NGN: ["NGN", "₦", "Nigerian naira", "Nigerian nairas"],
        EGP: ["EGP", "E£", "Egyptian pound", "Egyptian pounds"],
        AED: ["AED", "AED", "UAE dirham", "UAE dirhams"],
        SAR: ["SAR", "SAR", "Saudi riyal", "Saudi riyals"],
        ARS: ["ARS", "$", "Argentine peso", "Argentine pesos"],
        CLP: ["CLP", "$", "Chilean peso", "Chilean pesos"],
        COP: ["COP", "$", "Colombian peso", "Colombian pesos"],
        BTC: ["BTC", "BTC", "Bitcoin", "Bitcoins"],
    };
    // The regions where a currency is the local one, shown by its narrow
    // symbol (in Canada, CAD is just "$").
    const currencyRegion = (code) => code === "EUR" ? null : code.slice(0, 2);

    // The symbol a locale shows for a currency.
    const currencySymbol = (code, display, locale) => {
        const known = CURRENCIES[code];
        if (display === "code" || (!known && display !== "name")) return code;
        if (display === "narrowSymbol") return known[1];
        if (code === "JPY" && locale.language === "ja") return "\uffe5";
        if (code === "CNY" && locale.language === "zh") return "¥";
        if (currencyRegion(code) === regionOf(locale)) return known[1];
        return known[0];
    };

    // The units pages may format, as the standard allows: the short form
    // (singular, plural), the narrow form, and the long name (singular,
    // plural). A short form starting with "°" or "%" has no space before.
    // See https://tc39.es/ecma402/#table-sanctioned-single-unit-identifiers
    const UNITS = {
        acre: [["ac", "ac"], "ac", ["acre", "acres"]],
        bit: [["bit", "bit"], "bit", ["bit", "bits"]],
        byte: [["byte", "byte"], "B", ["byte", "bytes"]],
        celsius: [["°C", "°C"], "°C", ["degree Celsius", "degrees Celsius"]],
        centimeter: [["cm", "cm"], "cm", ["centimeter", "centimeters"]],
        day: [["day", "days"], "d", ["day", "days"]],
        degree: [["deg", "deg"], "°", ["degree", "degrees"]],
        fahrenheit: [["°F", "°F"], "°", ["degree Fahrenheit", "degrees Fahrenheit"]],
        "fluid-ounce": [["fl oz", "fl oz"], "fl oz", ["fluid ounce", "fluid ounces"]],
        foot: [["ft", "ft"], "′", ["foot", "feet"]],
        gallon: [["gal", "gal"], "gal", ["gallon", "gallons"]],
        gigabit: [["Gb", "Gb"], "Gb", ["gigabit", "gigabits"]],
        gigabyte: [["GB", "GB"], "GB", ["gigabyte", "gigabytes"]],
        gram: [["g", "g"], "g", ["gram", "grams"]],
        hectare: [["ha", "ha"], "ha", ["hectare", "hectares"]],
        hour: [["hr", "hr"], "h", ["hour", "hours"]],
        inch: [["in", "in"], "″", ["inch", "inches"]],
        kilobit: [["kb", "kb"], "kb", ["kilobit", "kilobits"]],
        kilobyte: [["kB", "kB"], "kB", ["kilobyte", "kilobytes"]],
        kilogram: [["kg", "kg"], "kg", ["kilogram", "kilograms"]],
        kilometer: [["km", "km"], "km", ["kilometer", "kilometers"]],
        liter: [["L", "L"], "L", ["liter", "liters"]],
        megabit: [["Mb", "Mb"], "Mb", ["megabit", "megabits"]],
        megabyte: [["MB", "MB"], "MB", ["megabyte", "megabytes"]],
        meter: [["m", "m"], "m", ["meter", "meters"]],
        microsecond: [["μs", "μs"], "μs", ["microsecond", "microseconds"]],
        mile: [["mi", "mi"], "mi", ["mile", "miles"]],
        "mile-scandinavian": [["smi", "smi"], "smi", ["mile-scandinavian", "miles-scandinavian"]],
        milliliter: [["mL", "mL"], "mL", ["milliliter", "milliliters"]],
        millimeter: [["mm", "mm"], "mm", ["millimeter", "millimeters"]],
        millisecond: [["ms", "ms"], "ms", ["millisecond", "milliseconds"]],
        minute: [["min", "min"], "m", ["minute", "minutes"]],
        month: [["mth", "mths"], "m", ["month", "months"]],
        nanosecond: [["ns", "ns"], "ns", ["nanosecond", "nanoseconds"]],
        ounce: [["oz", "oz"], "oz", ["ounce", "ounces"]],
        percent: [["%", "%"], "%", ["percent", "percent"]],
        petabyte: [["PB", "PB"], "PB", ["petabyte", "petabytes"]],
        pound: [["lb", "lb"], "#", ["pound", "pounds"]],
        second: [["sec", "sec"], "s", ["second", "seconds"]],
        stone: [["st", "st"], "st", ["stone", "stones"]],
        terabit: [["Tb", "Tb"], "Tb", ["terabit", "terabits"]],
        terabyte: [["TB", "TB"], "TB", ["terabyte", "terabytes"]],
        week: [["wk", "wks"], "w", ["week", "weeks"]],
        yard: [["yd", "yd"], "yd", ["yard", "yards"]],
        year: [["yr", "yrs"], "y", ["year", "years"]],
    };
    // Compound units with a name of their own.
    const SPECIAL_UNITS = {
        "kilometer-per-hour": ["km/h", "km/h", ["kilometer per hour", "kilometers per hour"]],
        "mile-per-hour": ["mph", "mph", ["mile per hour", "miles per hour"]],
        "meter-per-second": ["m/s", "m/s", ["meter per second", "meters per second"]],
        "liter-per-kilometer": ["L/km", "L/km", ["liter per kilometer", "liters per kilometer"]],
        "mile-per-gallon": ["mpg", "mpg", ["mile per gallon", "miles per gallon"]],
    };
    const isUnit = (unit) => {
        if (UNITS[unit] || SPECIAL_UNITS[unit]) return true;
        const [over, under, ...rest] = unit.split("-per-");
        return rest.length === 0 && under !== undefined && Boolean(UNITS[over] && UNITS[under]);
    };

    // How a unit is written after a number, and whether a space comes
    // between them. `many` says the number isn't one.
    const unitLabel = (unit, display, many) => {
        const which = many ? 1 : 0;
        const special = SPECIAL_UNITS[unit];
        if (special) {
            if (display === "long") return [special[2][which], true];
            return [display === "narrow" ? special[1] : special[0], display !== "narrow"];
        }
        const known = UNITS[unit];
        if (known) {
            if (display === "long") return [known[2][which], true];
            if (display === "narrow") return [known[1], false];
            const label = known[0][which];
            return [label, !/^[°%]/.test(label)];
        }
        const [over, under] = unit.split("-per-");
        if (display === "long") return [`${UNITS[over][2][which]} per ${UNITS[under][2][0]}`, true];
        const top = display === "narrow" ? UNITS[over][1] : UNITS[over][0][which];
        // The unit after "/" is written narrow: "MB/s".
        const bottom = UNITS[under][1];
        return [`${top}/${bottom}`, display !== "narrow"];
    };

    // ---- Numbers: exact decimal rounding --------------------------------

    // A number written out in decimal, so rounding is exact: `digits`
    // without leading or trailing zeros ("" for zero), and `point`, how
    // many digits come before the decimal point. 1234.5 is
    // { digits: "12345", point: 4 }; 0.05 is { digits: "5", point: -1 }.
    const DECIMAL = /^(\d*)(?:\.(\d*))?(?:e([+-]?\d+))?$/i;
    const toDecimal = (text) => {
        const match = DECIMAL.exec(text);
        if (!match) return { digits: "", point: 0 };
        const whole = match[1];
        const fraction = match[2] || "";
        let digits = whole + fraction;
        let point = whole.length + Number(match[3] || 0);
        const lead = digits.search(/[1-9]/);
        if (lead < 0) return { digits: "", point: 0 };
        digits = digits.slice(lead).replace(/0+$/, "");
        point -= lead;
        return { digits, point };
    };

    // What a formatter is given, as a sign and a decimal: Numbers as
    // JavaScript writes them (the shortest digits that give the Number
    // back), BigInts and numeric strings exactly.
    // See https://tc39.es/ecma402/#sec-tointlmathematicalvalue
    const toValue = (value) => {
        if (typeof value === "bigint") {
            const text = String(value);
            const negative = text.startsWith("-");
            return { negative, finite: true, decimal: toDecimal(negative ? text.slice(1) : text) };
        }
        if (typeof value === "string") {
            const trimmed = value.trim();
            const match = /^([+-]?)(\d+\.?\d*(?:e[+-]?\d+)?|\.\d+(?:e[+-]?\d+)?)$/i.exec(trimmed);
            if (match) {
                const decimal = toDecimal(match[2]);
                return { negative: match[1] === "-", finite: true, decimal };
            }
        }
        const number = Number(value);
        const negative = number < 0 || Object.is(number, -0);
        if (Number.isNaN(number)) return { negative: false, finite: false, nan: true };
        if (!Number.isFinite(number)) return { negative, finite: false, nan: false };
        return { negative, finite: true, decimal: toDecimal(String(Math.abs(number))) };
    };

    // Rounds `decimal` to `keep` digits from its start, the way `mode`
    // says. `keep` may be zero or less, when every digit is dropped.
    // See https://tc39.es/ecma402/#sec-intl.numberformat-rounding-modes
    const roundDigits = (decimal, keep, mode, negative) => {
        const { digits, point } = decimal;
        if (keep >= digits.length) return decimal;
        const dropped = keep < 0 ? "0".repeat(-keep) + digits : digits.slice(keep);
        const first = Number(dropped[0]);
        const restNonZero = /[1-9]/.test(dropped.slice(1));
        const anything = first > 0 || restNonZero;
        const above = first > 5 || (first === 5 && restNonZero);
        const exact = first === 5 && !restNonZero;
        const kept = keep > 0 ? digits.slice(0, keep) : "";
        const lastOdd = kept.length > 0 && Number(kept[kept.length - 1]) % 2 === 1;
        const up = anything && ({
            ceil: !negative,
            floor: negative,
            expand: true,
            trunc: false,
            halfCeil: above || (exact && !negative),
            halfFloor: above || (exact && negative),
            halfExpand: above || exact,
            halfTrunc: above,
            halfEven: above || (exact && lastOdd),
        })[mode];
        if (!up) return toDecimal(kept ? `${kept}e${point - kept.length}` : "0");
        if (keep <= 0) return { digits: "1", point: point - keep + 1 };
        // Adds one to the last kept digit, carrying.
        const raised = kept.split("").map(Number);
        let index = raised.length - 1;
        while (index >= 0 && raised[index] === 9) raised[index--] = 0;
        let newPoint = point;
        if (index < 0) {
            raised.unshift(1);
            newPoint += 1;
        } else {
            raised[index] += 1;
        }
        const text = raised.join("");
        return toDecimal(`${text}e${newPoint - text.length}`);
    };

    // Rounds to fraction digits or significant digits, as the formatter's
    // settings say, and gives the decimal with how many fraction digits
    // and significant digits it must at least show.
    // See https://tc39.es/ecma402/#sec-formatnumberstring
    const roundNumber = (decimal, digits, negative) => {
        const { mode } = digits;
        const byFraction = () => ({
            decimal: roundDigits(decimal, decimal.point + digits.maximumFractionDigits, mode, negative),
            minimumFraction: digits.minimumFractionDigits,
            minimumSignificant: 0,
            position: digits.maximumFractionDigits,
        });
        const bySignificant = () => ({
            decimal: roundDigits(decimal, digits.maximumSignificantDigits, mode, negative),
            minimumFraction: 0,
            minimumSignificant: digits.minimumSignificantDigits,
            position: digits.maximumSignificantDigits - (decimal.digits ? decimal.point : 1),
        });
        if (digits.type === "fraction") return byFraction();
        if (digits.type === "significant") return bySignificant();
        // "morePrecision" and "lessPrecision": both ways, keeping the one
        // that leaves more (or fewer) digits after the point.
        const fraction = byFraction();
        const significant = bySignificant();
        const morePrecise = significant.position > fraction.position ? significant : fraction;
        const lessPrecise = morePrecise === significant ? fraction : significant;
        return digits.type === "morePrecision" ? morePrecise : lessPrecise;
    };

    // The integer and fraction digits of a rounded decimal, padded to the
    // minimums.
    const decimalText = (rounded, minimumInteger, stripIfInteger) => {
        const { decimal, minimumFraction, minimumSignificant } = rounded;
        const { digits, point } = decimal;
        let integer = point > 0 ? digits.slice(0, point).padEnd(point, "0") : "";
        let fraction = point < 0 ? "0".repeat(-point) + digits : digits.slice(Math.max(point, 0));
        let wanted = minimumFraction;
        if (minimumSignificant > 0) {
            // Significant digits count from the first nonzero one.
            const shown = digits ? Math.max(point, 0) + fraction.length - (point < 0 ? -point : 0) : 0;
            const extra = minimumSignificant - Math.max(shown, digits ? 0 : 1);
            if (extra > 0) wanted = Math.max(wanted, fraction.length + extra);
            if (!digits) wanted = Math.max(wanted, minimumSignificant - 1);
        }
        if (stripIfInteger && !/[1-9]/.test(fraction)) {
            fraction = "";
            wanted = 0;
        }
        fraction = fraction.padEnd(wanted, "0");
        integer = integer.padStart(Math.max(minimumInteger, 1), "0");
        return { integer, fraction };
    };

    // Splits integer digits into groups with separators, as parts.
    const groupParts = (integer, symbols, grouping) => {
        const parts = [];
        const plain = grouping === "false" || grouping === false
            || (grouping === "min2" && integer.length < 5)
            || (grouping === "auto" && symbols.minimumGrouping === 2 && integer.length < 5)
            || integer.length < 4;
        if (plain) return [{ type: "integer", value: integer }];
        const groups = [];
        let rest = integer;
        groups.unshift(rest.slice(-3));
        rest = rest.slice(0, -3);
        const size = symbols.indian ? 2 : 3;
        while (rest.length > 0) {
            groups.unshift(rest.slice(-size));
            rest = rest.slice(0, -size);
        }
        groups.forEach((group, index) => {
            if (index > 0) parts.push({ type: "group", value: symbols.group });
            parts.push({ type: "integer", value: group });
        });
        return parts;
    };

    // The words compact notation puts after a number, by power of 1000.
    const COMPACT_SHORT = ["", "K", "M", "B", "T"];
    const COMPACT_LONG = ["", "thousand", "million", "billion", "trillion"];

    // Whether a plural rule calls `integer.fraction` "one", for English
    // words such as "1 megabyte".
    const englishOne = (integer, fraction) => integer === "1" && fraction === "";

    // A number formatted as parts.
    // See https://tc39.es/ecma402/#sec-formatnumericToParts
    const numberParts = (options, value) => {
        const symbols = options.symbols;
        const { negative } = value;
        const body = [];
        let one = false;
        let zero = false;
        if (!value.finite) {
            body.push(value.nan
                ? { type: "nan", value: "NaN" }
                : { type: "infinity", value: "∞" });
        } else {
            let decimal = value.decimal;
            if (options.style === "percent") {
                decimal = decimal.digits ? { digits: decimal.digits, point: decimal.point + 2 } : decimal;
            }
            let exponent = 0;
            let rounded;
            if (options.notation === "compact" || options.notation === "scientific" || options.notation === "engineering") {
                const magnitude = decimal.digits ? decimal.point - 1 : 0;
                const exponentOf = (power) => {
                    if (options.notation === "scientific") return power;
                    if (options.notation === "engineering") return Math.floor(power / 3) * 3;
                    return Math.min(Math.max(Math.floor(power / 3) * 3, 0), 12);
                };
                exponent = exponentOf(magnitude);
                const scaled = (power) => (decimal.digits ? { digits: decimal.digits, point: decimal.point - power } : decimal);
                rounded = roundNumber(scaled(exponent), options.digits, negative);
                // Rounding up may reach the next power: 999,999 is "1M".
                const roundedMagnitude = rounded.decimal.digits ? rounded.decimal.point - 1 + exponent : 0;
                if (exponentOf(roundedMagnitude) !== exponent) {
                    exponent = exponentOf(roundedMagnitude);
                    rounded = roundNumber(scaled(exponent), options.digits, negative);
                }
            } else {
                rounded = roundNumber(decimal, options.digits, negative);
            }
            const { integer, fraction } = decimalText(rounded, options.minimumIntegerDigits,
                options.trailingZeroDisplay === "stripIfInteger");
            zero = !/[1-9]/.test(integer + fraction);
            one = englishOne(integer, fraction);
            body.push(...groupParts(integer, symbols, options.useGrouping));
            if (fraction) {
                body.push({ type: "decimal", value: symbols.decimal });
                body.push({ type: "fraction", value: fraction });
            }
            if (options.notation === "scientific" || options.notation === "engineering") {
                body.push({ type: "exponentSeparator", value: "E" });
                if (exponent < 0) body.push({ type: "exponentMinusSign", value: "-" });
                body.push({ type: "exponentInteger", value: String(Math.abs(exponent)) });
            } else if (options.notation === "compact" && exponent > 0) {
                one = false;
                if (options.compactDisplay === "long") {
                    body.push({ type: "literal", value: " " });
                    body.push({ type: "compact", value: COMPACT_LONG[exponent / 3] });
                } else {
                    body.push({ type: "compact", value: COMPACT_SHORT[exponent / 3] });
                }
            }
        }
        // The sign, as signDisplay says.
        let sign = null;
        const showNegative = negative && !(zero && options.signDisplay === "negative");
        switch (options.signDisplay) {
            case "never": break;
            case "always": sign = showNegative || (negative && zero) ? "-" : "+"; break;
            case "exceptZero": sign = zero || (value.nan) ? null : (negative ? "-" : "+"); break;
            case "negative": sign = negative && !zero ? "-" : null; break;
            default: sign = negative ? "-" : null;
        }
        if (value.nan && options.signDisplay !== "always") sign = null;
        const parts = [];
        const signPart = sign === "-"
            ? { type: "minusSign", value: "-" }
            : sign === "+" ? { type: "plusSign", value: "+" } : null;
        if (options.style === "currency") {
            const display = options.currencyDisplay;
            if (display === "name") {
                if (signPart) parts.push(signPart);
                parts.push(...body);
                const names = CURRENCIES[options.currency];
                const name = names ? names[one ? 2 : 3] : options.currency;
                parts.push({ type: "literal", value: " " }, { type: "currency", value: name });
                return parts;
            }
            const symbol = currencySymbol(options.currency, display, options.locale);
            // Codes and letter symbols ("CHF") are set apart from the number.
            const spaced = symbols.currency === "spaced" || /[A-Za-z]$/.test(symbol);
            const accounting = options.currencySign === "accounting" && sign === "-";
            if (symbols.currency === "after") {
                if (accounting) parts.push({ type: "literal", value: "(" });
                else if (signPart) parts.push(signPart);
                parts.push(...body);
                parts.push({ type: "literal", value: NBSP }, { type: "currency", value: symbol });
                if (accounting) parts.push({ type: "literal", value: ")" });
            } else {
                if (accounting) parts.push({ type: "literal", value: "(" });
                else if (signPart) parts.push(signPart);
                parts.push({ type: "currency", value: symbol });
                if (spaced) parts.push({ type: "literal", value: NBSP });
                parts.push(...body);
                if (accounting) parts.push({ type: "literal", value: ")" });
            }
            return parts;
        }
        if (signPart) parts.push(signPart);
        parts.push(...body);
        if (options.style === "percent") {
            if (symbols.percentSpace) parts.push({ type: "literal", value: symbols.percentSpace });
            parts.push({ type: "percentSign", value: "%" });
        } else if (options.style === "unit") {
            const [label, space] = unitLabel(options.unit, options.unitDisplay, !one);
            if (space) parts.push({ type: "literal", value: " " });
            parts.push({ type: "unit", value: label });
        }
        return parts;
    };

    const joinParts = (parts) => parts.map((part) => part.value).join("");

    // Reads NumberFormat's digit options into one rounding setting.
    // See https://tc39.es/ecma402/#sec-setnfdigitoptions
    const digitOptions = (options, defaultMinimumFraction, defaultMaximumFraction, notation) => {
        const minimumIntegerDigits = getNumberOption(options, "minimumIntegerDigits", 1, 21, 1);
        const minimumFraction = options.minimumFractionDigits;
        const maximumFraction = options.maximumFractionDigits;
        const minimumSignificant = options.minimumSignificantDigits;
        const maximumSignificant = options.maximumSignificantDigits;
        const roundingIncrement = getNumberOption(options, "roundingIncrement", 1, 5000, 1);
        const mode = getOption(options, "roundingMode",
            ["ceil", "floor", "expand", "trunc", "halfCeil", "halfFloor", "halfExpand", "halfTrunc", "halfEven"],
            "halfExpand");
        const priority = getOption(options, "roundingPriority", ["auto", "morePrecision", "lessPrecision"], "auto");
        const trailingZeroDisplay = getOption(options, "trailingZeroDisplay", ["auto", "stripIfInteger"], "auto");
        const hasSignificant = minimumSignificant !== undefined || maximumSignificant !== undefined;
        const hasFraction = minimumFraction !== undefined || maximumFraction !== undefined;
        const result = {
            minimumIntegerDigits, mode, priority, roundingIncrement, trailingZeroDisplay,
            type: "fraction",
        };
        const needSignificant = priority !== "auto" || hasSignificant;
        const needFraction = priority !== "auto" || !hasSignificant;
        if (needSignificant) {
            result.minimumSignificantDigits = getNumberOption(options, "minimumSignificantDigits", 1, 21, 1);
            result.maximumSignificantDigits = getNumberOption(options, "maximumSignificantDigits",
                result.minimumSignificantDigits, 21, 21);
        }
        if (needFraction) {
            if (hasFraction) {
                let minimum = getNumberOption(options, "minimumFractionDigits", 0, 100, undefined);
                let maximum = getNumberOption(options, "maximumFractionDigits", 0, 100, undefined);
                if (minimum === undefined) minimum = Math.min(defaultMinimumFraction, maximum);
                else if (maximum === undefined) maximum = Math.max(defaultMaximumFraction, minimum);
                else if (minimum > maximum) throw new RangeError("maximumFractionDigits value is out of range.");
                result.minimumFractionDigits = minimum;
                result.maximumFractionDigits = maximum;
            } else {
                result.minimumFractionDigits = defaultMinimumFraction;
                result.maximumFractionDigits = defaultMaximumFraction;
            }
        }
        if (!needSignificant && !needFraction) {
            result.type = "fraction";
        } else if (priority === "auto") {
            result.type = hasSignificant ? "significant" : "fraction";
            if (!hasSignificant && !hasFraction && notation === "compact") {
                // Compact numbers keep two significant digits: 1.2K, 15K.
                result.type = "morePrecision";
                result.minimumFractionDigits = 0;
                result.maximumFractionDigits = 0;
                result.minimumSignificantDigits = 1;
                result.maximumSignificantDigits = 2;
                result.compactDefault = true;
            }
        } else {
            result.type = priority;
        }
        return result;
    };

    // `Intl.NumberFormat`: numbers as text in a locale's way.
    // It can be called without `new`, as old pages do.
    // See https://tc39.es/ecma402/#numberformat-objects
    function NumberFormat(locales, options) {
        if (!new.target) return new NumberFormat(locales, options);
        const locale = resolveLocale(locales);
        options = toOptions(options);
        getOption(options, "localeMatcher", ["lookup", "best fit"], "best fit");
        const numberingSystem = getOption(options, "numberingSystem", undefined, "latn");
        const style = getOption(options, "style", ["decimal", "percent", "currency", "unit"], "decimal");
        let currency = getOption(options, "currency", undefined, undefined);
        if (currency !== undefined) {
            if (!/^[a-z]{3}$/i.test(currency)) throw new RangeError(`Invalid currency code : ${currency}`);
            currency = currency.toUpperCase();
        }
        const currencyDisplay = getOption(options, "currencyDisplay", ["code", "symbol", "narrowSymbol", "name"], "symbol");
        const currencySign = getOption(options, "currencySign", ["standard", "accounting"], "standard");
        const unit = getOption(options, "unit", undefined, undefined);
        const unitDisplay = getOption(options, "unitDisplay", ["short", "narrow", "long"], "short");
        if (style === "currency" && currency === undefined) {
            throw new TypeError("Currency code is required with currency style.");
        }
        if (unit !== undefined && !isUnit(unit)) throw new RangeError(`Invalid unit argument for Intl.NumberFormat() '${unit}'`);
        if (style === "unit" && unit === undefined) throw new TypeError("Unit is required with unit style.");
        const notation = getOption(options, "notation", ["standard", "scientific", "engineering", "compact"], "standard");
        let defaultMinimum = 0;
        let defaultMaximum = 3;
        if (style === "currency" && notation === "standard") {
            defaultMinimum = CURRENCY_DIGITS[currency] ?? 2;
            defaultMaximum = defaultMinimum;
        } else if (style === "percent") {
            defaultMaximum = 0;
        }
        const digits = digitOptions(options, defaultMinimum, defaultMaximum, notation);
        const compactDisplay = getOption(options, "compactDisplay", ["short", "long"], "short");
        const groupingDefault = notation === "compact" ? "min2" : "auto";
        let useGrouping = options.useGrouping;
        if (useGrouping === undefined) useGrouping = groupingDefault;
        else if (useGrouping === true || useGrouping === "true" || useGrouping === "false") useGrouping = "always";
        else if (useGrouping === false || useGrouping === null || useGrouping === "") useGrouping = false;
        else {
            useGrouping = String(useGrouping);
            if (!["min2", "auto", "always"].includes(useGrouping)) {
                throw new RangeError(`Value ${useGrouping} out of range for Intl.NumberFormat options property useGrouping`);
            }
        }
        const signDisplay = getOption(options, "signDisplay", ["auto", "never", "always", "exceptZero", "negative"], "auto");
        settings.set(this, {
            kind: "NumberFormat",
            locale, numberingSystem, style, currency, currencyDisplay, currencySign, unit, unitDisplay,
            notation, compactDisplay, useGrouping, signDisplay, digits,
            minimumIntegerDigits: digits.minimumIntegerDigits,
            trailingZeroDisplay: digits.trailingZeroDisplay,
            symbols: numberSymbols(locale),
            bound: null,
        });
    }
    const formatNumber = (options, value) => joinParts(numberParts(options, toValue(value)));
    // Numbers in ranges: "3–5", "$3.00 – $5.00", "~5" when both look alike.
    const rangeParts = (options, start, end) => {
        if (start === undefined || end === undefined) throw new TypeError("start or end is undefined");
        const first = toValue(start);
        const second = toValue(end);
        if (first.nan || second.nan) throw new RangeError("Invalid range: NaN");
        const left = numberParts(options, first);
        const right = numberParts(options, second);
        if (joinParts(left) === joinParts(right)) {
            return [{ type: "approximatelySign", value: "~", source: "shared" },
                ...left.map((part) => ({ ...part, source: "shared" }))];
        }
        const plain = (parts) => parts.every((part) => ["integer", "group", "decimal", "fraction", "minusSign", "plusSign"].includes(part.type));
        const dash = plain(left) && plain(right) ? "–" : " – ";
        return [
            ...left.map((part) => ({ ...part, source: "startRange" })),
            { type: "literal", value: dash, source: "shared" },
            ...right.map((part) => ({ ...part, source: "endRange" })),
        ];
    };
    Object.defineProperties(NumberFormat.prototype, {
        format: {
            configurable: true,
            get() {
                const options = settingsOf(this, "NumberFormat");
                if (!options.bound) options.bound = (value) => formatNumber(options, value);
                return options.bound;
            },
        },
        formatToParts: {
            configurable: true, writable: true,
            value(value) { return numberParts(settingsOf(this, "NumberFormat"), toValue(value)); },
        },
        formatRange: {
            configurable: true, writable: true,
            value(start, end) { return joinParts(rangeParts(settingsOf(this, "NumberFormat"), start, end)); },
        },
        formatRangeToParts: {
            configurable: true, writable: true,
            value(start, end) { return rangeParts(settingsOf(this, "NumberFormat"), start, end); },
        },
        resolvedOptions: {
            configurable: true, writable: true,
            value() {
                const options = settingsOf(this, "NumberFormat");
                const { digits } = options;
                const result = {
                    locale: options.locale.tag,
                    numberingSystem: options.numberingSystem,
                    style: options.style,
                };
                if (options.style === "currency") {
                    Object.assign(result, {
                        currency: options.currency,
                        currencyDisplay: options.currencyDisplay,
                        currencySign: options.currencySign,
                    });
                }
                if (options.style === "unit") {
                    Object.assign(result, { unit: options.unit, unitDisplay: options.unitDisplay });
                }
                result.minimumIntegerDigits = digits.minimumIntegerDigits;
                if (digits.minimumFractionDigits !== undefined && !digits.compactDefault) {
                    result.minimumFractionDigits = digits.minimumFractionDigits;
                    result.maximumFractionDigits = digits.maximumFractionDigits;
                }
                if (digits.minimumSignificantDigits !== undefined && !digits.compactDefault) {
                    result.minimumSignificantDigits = digits.minimumSignificantDigits;
                    result.maximumSignificantDigits = digits.maximumSignificantDigits;
                }
                result.useGrouping = options.useGrouping;
                result.notation = options.notation;
                if (options.notation === "compact") result.compactDisplay = options.compactDisplay;
                result.signDisplay = options.signDisplay;
                result.roundingIncrement = digits.roundingIncrement;
                result.roundingMode = digits.mode;
                result.roundingPriority = digits.priority;
                result.trailingZeroDisplay = digits.trailingZeroDisplay;
                return result;
            },
        },
    });
    tag(NumberFormat, "Intl.NumberFormat");

    // ---- Plural rules ----------------------------------------------------

    // A number's plural category in a language, from its operands: `n` the
    // absolute value, `i` the integer digits, `v` how many fraction digits
    // are shown, `f` those digits as a number.
    // See https://unicode.org/reports/tr35/tr35-numbers.html#Language_Plural_Rules
    // and https://www.unicode.org/cldr/charts/latest/supplemental/language_plural_rules.html
    const CARDINAL_RULES = {
        // "1 day", "2 days"; 1.5 is "other".
        one: ({ i, v }) => (i === 1 && v === 0 ? "one" : "other"),
        // French and Brazilian Portuguese: 0, 1 and 1.5 are "one".
        zeroOne: ({ i }) => (i === 0 || i === 1 ? "one" : "other"),
        // Spanish counts 1 exactly.
        exactOne: ({ n }) => (n === 1 ? "one" : "other"),
        // Russian and Ukrainian: 1, 21 "one"; 2-4, 22 "few"; 5, 11 "many".
        east: ({ i, v }) => {
            if (v !== 0) return "other";
            if (i % 10 === 1 && i % 100 !== 11) return "one";
            if (i % 10 >= 2 && i % 10 <= 4 && !(i % 100 >= 12 && i % 100 <= 14)) return "few";
            return "many";
        },
        polish: ({ i, v }) => {
            if (v !== 0) return "other";
            if (i === 1) return "one";
            if (i % 10 >= 2 && i % 10 <= 4 && !(i % 100 >= 12 && i % 100 <= 14)) return "few";
            return "many";
        },
        czech: ({ i, v }) => {
            if (v !== 0) return "many";
            if (i === 1) return "one";
            if (i >= 2 && i <= 4) return "few";
            return "other";
        },
        hebrew: ({ i, v }) => (v === 0 && i === 1 ? "one" : v === 0 && i === 2 ? "two" : "other"),
        arabic: ({ n }) => {
            if (n === 0) return "zero";
            if (n === 1) return "one";
            if (n === 2) return "two";
            if (Number.isInteger(n) && n % 100 >= 3 && n % 100 <= 10) return "few";
            if (Number.isInteger(n) && n % 100 >= 11) return "many";
            return "other";
        },
        none: () => "other",
    };
    const CARDINAL_BY_LANGUAGE = {
        fr: "zeroOne", pt: "zeroOne", hi: "zeroOne", bn: "zeroOne", fa: "zeroOne",
        es: "exactOne", el: "exactOne", hu: "exactOne", tr: "exactOne", bg: "exactOne",
        ru: "east", uk: "east", be: "east", pl: "polish", cs: "czech", sk: "czech",
        he: "hebrew", ar: "arabic",
        ja: "none", zh: "none", ko: "none", th: "none", vi: "none", id: "none", ms: "none",
    };
    const CARDINAL_CATEGORIES = {
        one: ["one", "other"], zeroOne: ["one", "other"], exactOne: ["one", "other"],
        east: ["few", "many", "one", "other"], polish: ["few", "many", "one", "other"],
        czech: ["few", "many", "one", "other"], hebrew: ["one", "two", "other"],
        arabic: ["few", "many", "one", "two", "zero", "other"], none: ["other"],
    };
    const cardinalRule = (language) => {
        const rule = CARDINAL_BY_LANGUAGE[language];
        if (rule) return rule;
        // pt-PT counts like English.
        return "one";
    };
    // Ordinals: English "1st 2nd 3rd 4th 11th 21st"; French "1er"; others
    // have one form.
    const ordinalRule = (language, { n }) => {
        if (language === "en") {
            if (n % 10 === 1 && n % 100 !== 11) return "one";
            if (n % 10 === 2 && n % 100 !== 12) return "two";
            if (n % 10 === 3 && n % 100 !== 13) return "few";
            return "other";
        }
        if (language === "fr") return n === 1 ? "one" : "other";
        return "other";
    };

    // `Intl.PluralRules`: which plural form a number takes.
    // See https://tc39.es/ecma402/#pluralrules-objects
    class PluralRules {
        constructor(locales, options) {
            const locale = resolveLocale(locales);
            options = toOptions(options);
            const type = getOption(options, "type", ["cardinal", "ordinal"], "cardinal");
            const digits = digitOptions(options, 0, 3, "standard");
            settings.set(this, { kind: "PluralRules", locale, type, digits });
        }
        select(value) {
            const options = settingsOf(this, "PluralRules");
            return pluralOf(options, Number(value));
        }
        selectRange(start, end) {
            if (start === undefined || end === undefined) throw new TypeError("start or end is undefined");
            return this.select(end);
        }
        resolvedOptions() {
            const options = settingsOf(this, "PluralRules");
            const { digits } = options;
            const categories = options.type === "ordinal"
                ? (options.locale.language === "en" ? ["few", "one", "two", "other"]
                    : options.locale.language === "fr" ? ["one", "other"] : ["other"])
                : CARDINAL_CATEGORIES[cardinalRule(options.locale.language)];
            const result = {
                locale: options.locale.tag,
                type: options.type,
                minimumIntegerDigits: digits.minimumIntegerDigits,
            };
            if (digits.minimumFractionDigits !== undefined) {
                result.minimumFractionDigits = digits.minimumFractionDigits;
                result.maximumFractionDigits = digits.maximumFractionDigits;
            }
            if (digits.minimumSignificantDigits !== undefined) {
                result.minimumSignificantDigits = digits.minimumSignificantDigits;
                result.maximumSignificantDigits = digits.maximumSignificantDigits;
            }
            result.pluralCategories = [...categories];
            result.roundingIncrement = digits.roundingIncrement;
            result.roundingMode = digits.mode;
            result.roundingPriority = digits.priority;
            result.trailingZeroDisplay = digits.trailingZeroDisplay;
            return result;
        }
        static supportedLocalesOf(locales) { return canonicalLocales(locales); }
    }
    tag(PluralRules, "Intl.PluralRules");

    // The category of a number, rounded as `options.digits` says.
    const pluralOf = (options, number) => {
        if (!Number.isFinite(number)) return "other";
        const value = toValue(Math.abs(number));
        const { integer, fraction } = decimalText(roundNumber(value.decimal, options.digits, false),
            options.digits.minimumIntegerDigits, false);
        const operands = {
            n: Number(`${integer}.${fraction || "0"}`),
            i: Number(integer),
            v: fraction.length,
            f: Number(fraction || "0"),
        };
        if (options.type === "ordinal") return ordinalRule(options.locale.language, operands);
        return CARDINAL_RULES[cardinalRule(options.locale.language)](operands);
    };

    // ---- Time zones --------------------------------------------------------

    // When daylight saving time starts and ends, in UTC milliseconds, for a
    // zone `standard` minutes from UTC, in `year`.
    // See https://www.timeanddate.com/time/dst/
    const nthSunday = (year, month, n) => {
        // The day of the month of the nth Sunday (n = -1 for the last).
        if (n > 0) {
            const first = new Date(Date.UTC(year, month, 1)).getUTCDay();
            return 1 + ((7 - first) % 7) + (n - 1) * 7;
        }
        const lastDay = new Date(Date.UTC(year, month + 1, 0));
        return lastDay.getUTCDate() - lastDay.getUTCDay();
    };
    const DST_RULES = {
        // Second Sunday of March to the first of November, at 2am local.
        us: (year, standard) => [
            Date.UTC(year, 2, nthSunday(year, 2, 2), 2) - standard * 60000,
            Date.UTC(year, 10, nthSunday(year, 10, 1), 1) - standard * 60000,
        ],
        // Last Sunday of March to the last of October, at 1am UTC.
        eu: (year) => [
            Date.UTC(year, 2, nthSunday(year, 2, -1), 1),
            Date.UTC(year, 9, nthSunday(year, 9, -1), 1),
        ],
        // Southern: first Sunday of October to the first of April.
        au: (year, standard) => [
            Date.UTC(year, 9, nthSunday(year, 9, 1), 2) - standard * 60000,
            Date.UTC(year, 3, nthSunday(year, 3, 1), 2) - standard * 60000,
        ],
        // Last Sunday of September to the first of April.
        nz: (year, standard) => [
            Date.UTC(year, 8, nthSunday(year, 8, -1), 2) - standard * 60000,
            Date.UTC(year, 3, nthSunday(year, 3, 1), 2) - standard * 60000,
        ],
    };

    // The time zones known by name: minutes from UTC in standard time,
    // the daylight saving rule, and for North America the abbreviations
    // and generic name.
    const US_ZONES = {
        Eastern: [-300, "E"], Central: [-360, "C"], Mountain: [-420, "M"], Pacific: [-480, "P"],
        Alaska: [-540, "AK"], Hawaii: [-600, "H"],
    };
    const ZONES = {
        UTC: [0, null],
        "America/New_York": [-300, "us", "Eastern"], "America/Detroit": [-300, "us", "Eastern"],
        "America/Toronto": [-300, "us", "Eastern"], "America/Chicago": [-360, "us", "Central"],
        "America/Winnipeg": [-360, "us", "Central"], "America/Denver": [-420, "us", "Mountain"],
        "America/Edmonton": [-420, "us", "Mountain"], "America/Phoenix": [-420, null, "Mountain"],
        "America/Los_Angeles": [-480, "us", "Pacific"], "America/Vancouver": [-480, "us", "Pacific"],
        "America/Anchorage": [-540, "us", "Alaska"], "Pacific/Honolulu": [-600, null, "Hawaii"],
        "America/Halifax": [-240, "us"], "America/St_Johns": [-210, "us"],
        "America/Mexico_City": [-360, null], "America/Bogota": [-300, null], "America/Lima": [-300, null],
        "America/Caracas": [-240, null], "America/Santiago": [-240, null], "America/Sao_Paulo": [-180, null],
        "America/Argentina/Buenos_Aires": [-180, null], "America/Buenos_Aires": [-180, null],
        "Atlantic/Reykjavik": [0, null], "Europe/London": [0, "eu"], "Europe/Dublin": [0, "eu"],
        "Europe/Lisbon": [0, "eu"], "Africa/Casablanca": [60, null], "Africa/Lagos": [60, null],
        "Europe/Paris": [60, "eu"], "Europe/Berlin": [60, "eu"], "Europe/Madrid": [60, "eu"],
        "Europe/Rome": [60, "eu"], "Europe/Amsterdam": [60, "eu"], "Europe/Brussels": [60, "eu"],
        "Europe/Vienna": [60, "eu"], "Europe/Zurich": [60, "eu"], "Europe/Stockholm": [60, "eu"],
        "Europe/Oslo": [60, "eu"], "Europe/Copenhagen": [60, "eu"], "Europe/Warsaw": [60, "eu"],
        "Europe/Prague": [60, "eu"], "Europe/Budapest": [60, "eu"], "Europe/Belgrade": [60, "eu"],
        "Europe/Athens": [120, "eu"], "Europe/Helsinki": [120, "eu"], "Europe/Kiev": [120, "eu"],
        "Europe/Kyiv": [120, "eu"], "Europe/Bucharest": [120, "eu"], "Europe/Sofia": [120, "eu"],
        "Europe/Riga": [120, "eu"], "Europe/Vilnius": [120, "eu"], "Europe/Tallinn": [120, "eu"],
        "Asia/Jerusalem": [120, null], "Africa/Cairo": [120, null], "Africa/Johannesburg": [120, null],
        "Europe/Istanbul": [180, null], "Europe/Moscow": [180, null], "Asia/Riyadh": [180, null],
        "Africa/Nairobi": [180, null], "Asia/Tehran": [210, null], "Asia/Dubai": [240, null],
        "Asia/Karachi": [300, null], "Asia/Kolkata": [330, null], "Asia/Calcutta": [330, null],
        "Asia/Kathmandu": [345, null], "Asia/Dhaka": [360, null], "Asia/Bangkok": [420, null],
        "Asia/Jakarta": [420, null], "Asia/Ho_Chi_Minh": [420, null], "Asia/Shanghai": [480, null],
        "Asia/Hong_Kong": [480, null], "Asia/Singapore": [480, null], "Asia/Taipei": [480, null],
        "Asia/Manila": [480, null], "Australia/Perth": [480, null], "Asia/Tokyo": [540, null],
        "Asia/Seoul": [540, null], "Australia/Adelaide": [570, "au"], "Australia/Darwin": [570, null],
        "Australia/Brisbane": [600, null], "Australia/Sydney": [600, "au"],
        "Australia/Melbourne": [600, "au"], "Australia/Hobart": [600, "au"],
        "Pacific/Auckland": [720, "nz"],
    };
    const ZONE_ALIASES = { "etc/utc": "UTC", "etc/gmt": "UTC", gmt: "UTC", "etc/uct": "UTC", uct: "UTC", "etc/zulu": "UTC", zulu: "UTC", "etc/universal": "UTC", universal: "UTC", "etc/greenwich": "UTC" };
    const ZONE_NAMES = new Map(Object.keys(ZONES).map((name) => [name.toLowerCase(), name]));

    // A time zone: its name, and how many minutes it is from UTC at a
    // moment. Zones we don't know are treated as UTC, rather than throwing
    // as browsers do for names they don't know, since ours are fewer.
    const resolveZone = (name) => {
        if (name === undefined) return localZone();
        const text = String(name);
        const lower = text.toLowerCase();
        const offset = /^([+-])(\d{2}):?(\d{2})?$/.exec(text);
        if (offset) {
            const minutes = (offset[1] === "-" ? -1 : 1) * (Number(offset[2]) * 60 + Number(offset[3] || 0));
            if (Math.abs(minutes) >= 24 * 60) throw new RangeError(`Invalid time zone specified: ${text}`);
            const label = `${offset[1]}${offset[2]}:${offset[3] || "00"}`;
            return { id: label, offset: () => minutes };
        }
        const etc = /^etc\/gmt([+-])(\d{1,2})$/.exec(lower);
        if (etc) {
            // POSIX's sign is backwards: Etc/GMT+5 is five hours behind.
            const hours = Number(etc[2]);
            if (hours > 14) throw new RangeError(`Invalid time zone specified: ${text}`);
            const minutes = (etc[1] === "+" ? -60 : 60) * hours;
            return { id: hours === 0 ? "UTC" : `Etc/GMT${etc[1]}${hours}`, offset: () => minutes };
        }
        const id = ZONE_ALIASES[lower] || (lower === "utc" ? "UTC" : ZONE_NAMES.get(lower));
        if (id) {
            const [standard, rule, area] = ZONES[id];
            return { id, area, rule, standard, offset: (ms) => standard + (isDaylight(rule, standard, ms) ? 60 : 0) };
        }
        if (!/^[A-Za-z][A-Za-z0-9_+\-/]*$/.test(text)) throw new RangeError(`Invalid time zone specified: ${text}`);
        return { id: text, offset: () => 0 };
    };
    const isDaylight = (rule, standard, ms) => {
        if (!rule) return false;
        const year = new Date(ms + standard * 60000).getUTCFullYear();
        const [start, end] = DST_RULES[rule](year, standard);
        return start < end ? ms >= start && ms < end : ms >= start || ms < end;
    };

    // The zone the computer is in, as JavaScript's Date sees it, named by
    // the first known zone that agrees in January and July.
    let local = null;
    const localZone = () => {
        if (local) return local;
        const year = new Date().getFullYear();
        const winter = -new Date(year, 0, 1).getTimezoneOffset();
        const summer = -new Date(year, 6, 1).getTimezoneOffset();
        let id = winter === 0 && summer === 0 ? "UTC" : null;
        for (const [name, [standard, rule]] of Object.entries(ZONES)) {
            if (id) break;
            const jan = standard + (isDaylight(rule, standard, Date.UTC(year, 0, 1)) ? 60 : 0);
            const jul = standard + (isDaylight(rule, standard, Date.UTC(year, 6, 1)) ? 60 : 0);
            if (jan === winter && jul === summer) id = name;
        }
        if (!id) {
            const hours = -winter / 60;
            id = Number.isInteger(hours) ? `Etc/GMT${hours >= 0 ? "+" : ""}${hours}` : "UTC";
        }
        const known = ZONES[id];
        local = {
            id,
            area: known && known[2],
            rule: known && known[1],
            standard: known ? known[0] : winter,
            offset: (ms) => -new Date(ms).getTimezoneOffset(),
        };
        return local;
    };

    // "+5:30" or "+05:30" for an offset in minutes; "" for none.
    const offsetText = (minutes, long) => {
        if (minutes === 0) return "";
        const sign = minutes < 0 ? "-" : "+";
        const hours = Math.floor(Math.abs(minutes) / 60);
        const rest = Math.abs(minutes) % 60;
        if (long) return `${sign}${String(hours).padStart(2, "0")}:${String(rest).padStart(2, "0")}`;
        return `${sign}${hours}${rest ? `:${String(rest).padStart(2, "0")}` : ""}`;
    };

    // A zone's name at a moment, as `timeZoneName` asks.
    const zoneName = (zone, offset, style) => {
        const daylight = zone.standard !== undefined && offset !== zone.standard;
        const us = zone.area && US_ZONES[zone.area];
        if (zone.id === "UTC" && (style === "short" || style === "long")) {
            return style === "short" ? "UTC" : "Coordinated Universal Time";
        }
        if (us) {
            if (style === "short") return `${us[1]}${daylight ? "D" : "S"}T`;
            if (style === "long") return `${zone.area} ${daylight ? "Daylight" : "Standard"} Time`;
            if (style === "shortGeneric") return `${us[1]}T`;
            if (style === "longGeneric") return `${zone.area} Time`;
        }
        if (style === "long" || style === "longOffset" || style === "longGeneric") {
            return `GMT${offsetText(offset, true)}`;
        }
        return `GMT${offsetText(offset, false)}`;
    };

    // ---- Dates -------------------------------------------------------------

    const MONTHS = ["January", "February", "March", "April", "May", "June", "July",
        "August", "September", "October", "November", "December"];
    const WEEKDAYS = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
    const named = (names, index, style) =>
        style === "long" ? names[index] : style === "narrow" ? names[index][0] : names[index].slice(0, 3);
    const pad2 = (number) => String(number).padStart(2, "0");

    // How a language writes dates: the order of day, month and year and
    // what goes between them in numeric dates; whether it pads days and
    // months to two digits; whether text dates read "January 2" or
    // "2 January"; and whether it uses a 12-hour clock.
    // See https://cldr.unicode.org/translation/date-time/date-time-patterns
    const DATE_DOT = ["de", "ru", "uk", "pl", "cs", "sk", "fi", "nb", "no", "da", "tr", "ro", "bg", "hr", "sr", "et", "lv"];
    const DATE_PADDED = ["fr", "ru", "uk", "pt", "tr", "ro", "bg", "lv", "et", "sr", "hr", "el", "nb", "no"];
    const TWELVE_HOUR = ["en", "hi", "ko", "ar", "bn"];
    const dateData = (locale) => {
        const { language } = locale;
        const region = regionOf(locale);
        let order = "dmy";
        let separator = "/";
        let padDay = DATE_PADDED.includes(language);
        let padMonth = padDay;
        let after = "";
        if (language === "en" && ["US", "PH", "PR", "UM", "VI", "AS", "GU", "MP"].includes(region)) order = "mdy";
        if (["ja", "zh", "ko", "hu", "lt", "sv"].includes(language) || (language === "en" && region === "CA")) order = "ymd";
        if (DATE_DOT.includes(language)) separator = ".";
        if (language === "nl") separator = "-";
        if (language === "sv" || (language === "en" && region === "CA")) {
            separator = "-";
            padDay = padMonth = true;
        }
        if (language === "ko" || language === "hu") {
            separator = ". ";
            after = ".";
        }
        if (language === "en" && order === "dmy" && region !== "IN") padDay = padMonth = true;
        if (language === "pl") padMonth = true;
        const twelveHour = TWELVE_HOUR.includes(language)
            && !(language === "en" && ["GB", "IE", "150", "DE", "FR", "NL", "SE", "DK", "FI", "CH", "AT", "BE", "IL", "ZA", "SG", "MT"].includes(region));
        return {
            order, separator, padDay, padMonth, after,
            text: order === "mdy" || order === "ymd" ? "monthFirst" : "dayFirst",
            dayDot: ["de", "da", "nb", "no", "fi", "cs", "sk"].includes(language),
            twelveHour,
            pad24: !["ja", "zh", "ko"].includes(language),
            shortYear: (language === "en" && order === "mdy") || ["de", "it", "es", "nl"].includes(language),
            shortPadded: language === "de" || language === "it" || language === "nl",
            atJoiner: language === "en",
            // "a.m." in Canada, "am" in Britain and elsewhere, "AM" in the US.
            periods: language !== "en" || order === "mdy" ? ["AM", "PM"]
                : region === "CA" ? ["a.m.", "p.m."] : ["am", "pm"],
            // What goes between a date and a time.
            joiner: language === "sv" ? " " : ", ",
        };
    };

    // The date and time options, in the order resolvedOptions lists them,
    // with the values each allows.
    const DATE_FIELDS = [
        ["weekday", ["narrow", "short", "long"]],
        ["era", ["narrow", "short", "long"]],
        ["year", ["2-digit", "numeric"]],
        ["month", ["2-digit", "numeric", "narrow", "short", "long"]],
        ["day", ["2-digit", "numeric"]],
        ["dayPeriod", ["narrow", "short", "long"]],
        ["hour", ["2-digit", "numeric"]],
        ["minute", ["2-digit", "numeric"]],
        ["second", ["2-digit", "numeric"]],
        ["fractionalSecondDigits", null],
        ["timeZoneName", ["short", "long", "shortOffset", "longOffset", "shortGeneric", "longGeneric"]],
    ];
    const STYLES = ["full", "long", "medium", "short"];

    // The fields `dateStyle` and `timeStyle` stand for.
    const styleFields = (dateStyle, timeStyle, data) => {
        const fields = {};
        if (dateStyle === "full") Object.assign(fields, { weekday: "long", year: "numeric", month: "long", day: "numeric" });
        if (dateStyle === "long") Object.assign(fields, { year: "numeric", month: "long", day: "numeric" });
        if (dateStyle === "medium") Object.assign(fields, { year: "numeric", month: "short", day: "numeric" });
        if (dateStyle === "short") {
            const padded = data.shortPadded ? "2-digit" : "numeric";
            Object.assign(fields, { year: data.shortYear ? "2-digit" : "numeric", month: padded, day: padded });
        }
        if (timeStyle) Object.assign(fields, { hour: "numeric", minute: "2-digit" });
        if (timeStyle === "medium" || timeStyle === "long" || timeStyle === "full") fields.second = "2-digit";
        if (timeStyle === "long") fields.timeZoneName = "short";
        if (timeStyle === "full") fields.timeZoneName = "long";
        return fields;
    };

    // `Intl.DateTimeFormat`: dates and times as text in a locale's way.
    // `required` and `defaults` are for Date's toLocale methods, which
    // fill in the date, the time or both when no field is asked for.
    // See https://tc39.es/ecma402/#sec-createdatetimeformat
    function DateTimeFormat(locales, options) {
        if (!new.target) return new DateTimeFormat(locales, options);
        setUpDateTimeFormat(this, locales, options, "any", "date");
    }
    const setUpDateTimeFormat = (target, locales, options, required, defaults) => {
        const locale = resolveLocale(locales);
        options = toOptions(options);
        getOption(options, "localeMatcher", ["lookup", "best fit"], "best fit");
        const calendar = getOption(options, "calendar", undefined, "gregory");
        const numberingSystem = getOption(options, "numberingSystem", undefined, "latn");
        const hour12 = options.hour12 === undefined ? undefined : Boolean(options.hour12);
        const hourCycleOption = getOption(options, "hourCycle", ["h11", "h12", "h23", "h24"], undefined);
        const zone = resolveZone(options.timeZone);
        const fields = {};
        for (const [name, allowed] of DATE_FIELDS) {
            if (name === "fractionalSecondDigits") {
                const digits = getNumberOption(options, name, 1, 3, undefined);
                if (digits !== undefined) fields[name] = digits;
            } else {
                const value = getOption(options, name, allowed, undefined);
                if (value !== undefined) fields[name] = value;
            }
        }
        const dateStyle = getOption(options, "dateStyle", STYLES, undefined);
        const timeStyle = getOption(options, "timeStyle", STYLES, undefined);
        const data = dateData(locale);
        if (dateStyle || timeStyle) {
            if (Object.keys(fields).length > 0) {
                throw new TypeError("Can't set option " + Object.keys(fields)[0] + " when dateStyle or timeStyle is used");
            }
            if (required === "date" && !dateStyle) throw new TypeError("Invalid option : timeStyle");
            if (required === "time" && !timeStyle) throw new TypeError("Invalid option : dateStyle");
            Object.assign(fields, styleFields(dateStyle, timeStyle, data));
        } else {
            const hasDate = ["weekday", "year", "month", "day"].some((name) => fields[name] !== undefined);
            const hasTime = ["dayPeriod", "hour", "minute", "second", "fractionalSecondDigits"].some((name) => fields[name] !== undefined);
            let needDefaults = true;
            if ((required === "date" || required === "any") && hasDate) needDefaults = false;
            if ((required === "time" || required === "any") && hasTime) needDefaults = false;
            if (needDefaults && (defaults === "date" || defaults === "all")) {
                Object.assign(fields, { year: "numeric", month: "numeric", day: "numeric" });
            }
            if (needDefaults && (defaults === "time" || defaults === "all")) {
                Object.assign(fields, { hour: "numeric", minute: "numeric", second: "numeric" });
            }
            // Minutes and seconds next to other time fields are padded.
            if (fields.hour && fields.minute) fields.minute = "2-digit";
            if ((fields.minute || fields.hour) && fields.second) fields.second = "2-digit";
            if (fields.second && fields.minute) fields.minute = "2-digit";
        }
        let hourCycle;
        if (fields.hour) {
            if (hour12 !== undefined) hourCycle = hour12 ? "h12" : "h23";
            else if (hourCycleOption) hourCycle = hourCycleOption;
            else if (["h11", "h12", "h23", "h24"].includes(locale.keywords.hc)) hourCycle = locale.keywords.hc;
            else hourCycle = data.twelveHour ? "h12" : "h23";
        }
        settings.set(target, {
            kind: "DateTimeFormat",
            locale, calendar, numberingSystem, zone, fields, hourCycle, dateStyle, timeStyle, data,
            bound: null,
        });
    };

    // The local date and time `time` (milliseconds since 1970) shows in
    // the formatter's zone.
    const moment = (options, time) => {
        const offset = options.zone.offset(time);
        const shifted = new Date(time + offset * 60000);
        return {
            offset,
            year: shifted.getUTCFullYear(),
            month: shifted.getUTCMonth(),
            day: shifted.getUTCDate(),
            weekday: shifted.getUTCDay(),
            hour: shifted.getUTCHours(),
            minute: shifted.getUTCMinutes(),
            second: shifted.getUTCSeconds(),
            millisecond: shifted.getUTCMilliseconds(),
        };
    };

    const literal = (value) => ({ type: "literal", value });

    // The date's part of a formatted date and time.
    const dateParts = (options, fields, when) => {
        const { data } = options;
        const weekday = fields.weekday && { type: "weekday", value: named(WEEKDAYS, when.weekday, fields.weekday) };
        const beforeChrist = when.year <= 0;
        const era = fields.era && {
            type: "era",
            value: fields.era === "long"
                ? (beforeChrist ? "Before Christ" : "Anno Domini")
                : fields.era === "narrow" ? (beforeChrist ? "B" : "A") : (beforeChrist ? "BC" : "AD"),
        };
        const shownYear = fields.era && beforeChrist ? 1 - when.year : when.year;
        const year = fields.year && {
            type: "year",
            value: fields.year === "2-digit" ? pad2(Math.abs(shownYear) % 100) : String(shownYear),
        };
        const textMonth = ["long", "short", "narrow"].includes(fields.month);
        const parts = [];
        if (textMonth) {
            const month = { type: "month", value: named(MONTHS, when.month, fields.month) };
            const day = fields.day && { type: "day", value: fields.day === "2-digit" ? pad2(when.day) : String(when.day) };
            if (data.text === "monthFirst") {
                // "January 2, 2024", "Jan 2", "January 2024".
                parts.push(month);
                if (day) parts.push(literal(" "), day);
                if (year) parts.push(literal(day ? ", " : " "), year);
            } else {
                // "2 January 2024", "2. January 2024".
                if (day) parts.push(day, literal(data.dayDot ? ". " : " "));
                parts.push(month);
                if (year) parts.push(literal(" "), year);
            }
        } else if (fields.month || (fields.day && fields.year)) {
            // "1/2/2024", "02/01/2024", "2.1.2024", "2024/1/2".
            const pieces = {
                d: fields.day && {
                    type: "day",
                    value: fields.day === "2-digit" || data.padDay ? pad2(when.day) : String(when.day),
                },
                m: fields.month && {
                    type: "month",
                    value: fields.month === "2-digit" || data.padMonth ? pad2(when.month + 1) : String(when.month + 1),
                },
                y: year,
            };
            const present = data.order.split("").map((key) => pieces[key]).filter((piece) => piece);
            present.forEach((piece, index) => {
                if (index > 0) parts.push(literal(data.separator));
                parts.push(piece);
            });
            if (data.after) parts.push(literal(data.after));
        } else {
            const day = fields.day && { type: "day", value: fields.day === "2-digit" ? pad2(when.day) : String(when.day) };
            [day, year].filter((piece) => piece).forEach((piece, index) => {
                if (index > 0) parts.push(literal(" "));
                parts.push(piece);
            });
        }
        if (era) {
            if (parts.length) parts.push(literal(" "));
            parts.push(era);
        }
        if (weekday) {
            if (parts.length) parts.unshift(weekday, literal(", "));
            else parts.push(weekday);
        }
        return parts;
    };

    // The times of day `dayPeriod` names, in English.
    const flexiblePeriod = (hour, minute) => {
        if (hour === 12 && minute === 0) return "noon";
        if (hour >= 6 && hour < 12) return "in the morning";
        if (hour >= 12 && hour < 18) return "in the afternoon";
        if (hour >= 18 && hour < 21) return "in the evening";
        return "at night";
    };

    // The time's part of a formatted date and time.
    const timeParts = (options, fields, when) => {
        const parts = [];
        const cycle = options.hourCycle;
        const twelve = cycle === "h12" || cycle === "h11";
        if (fields.hour) {
            let hour = when.hour;
            if (cycle === "h12") hour = hour % 12 || 12;
            else if (cycle === "h11") hour %= 12;
            else if (cycle === "h24") hour = hour || 24;
            const padded = fields.hour === "2-digit" || (!twelve && options.data.pad24);
            parts.push({ type: "hour", value: padded ? pad2(hour) : String(hour) });
        }
        if (fields.minute) {
            if (parts.length) parts.push(literal(":"));
            parts.push({ type: "minute", value: fields.minute === "2-digit" ? pad2(when.minute) : String(when.minute) });
        }
        if (fields.second) {
            if (parts.length) parts.push(literal(":"));
            parts.push({ type: "second", value: fields.second === "2-digit" ? pad2(when.second) : String(when.second) });
        }
        if (fields.fractionalSecondDigits) {
            if (parts.length) parts.push(literal("."));
            parts.push({
                type: "fractionalSecond",
                value: String(when.millisecond).padStart(3, "0").slice(0, fields.fractionalSecondDigits),
            });
        }
        if (fields.hour && twelve) {
            const value = fields.dayPeriod
                ? flexiblePeriod(when.hour, when.minute)
                : options.data.periods[when.hour < 12 ? 0 : 1];
            parts.push(literal(" "), { type: "dayPeriod", value });
        } else if (fields.dayPeriod && !fields.hour) {
            parts.push({ type: "dayPeriod", value: flexiblePeriod(when.hour, when.minute) });
        }
        return parts;
    };

    // A date and time formatted as parts.
    // See https://tc39.es/ecma402/#sec-formatdatetimepattern
    const dateTimeParts = (options, date) => {
        const time = date === undefined ? Date.now() : Number(date);
        if (!Number.isFinite(time) || Math.abs(time) > 8.64e15) throw new RangeError("Invalid time value");
        const when = moment(options, time);
        const { fields } = options;
        const date_ = dateParts(options, fields, when);
        const time_ = timeParts(options, fields, when);
        let parts;
        if (date_.length && time_.length) {
            const at = options.data.atJoiner && (options.dateStyle === "full" || options.dateStyle === "long");
            parts = [...date_, literal(at ? " at " : options.data.joiner), ...time_];
        } else {
            parts = date_.length ? date_ : time_;
        }
        if (fields.timeZoneName) {
            if (parts.length) parts.push(literal(time_.length ? " " : ", "));
            parts.push({ type: "timeZoneName", value: zoneName(options.zone, when.offset, fields.timeZoneName) });
        }
        return parts;
    };

    const formatDate = (options, date) => joinParts(dateTimeParts(options, date));
    // Dates in ranges: "1/2/2024 – 1/5/2024", thin spaces around the dash.
    const dateRangeParts = (options, start, end) => {
        if (start === undefined || end === undefined) throw new TypeError("startDate or endDate is undefined");
        const left = dateTimeParts(options, start);
        const right = dateTimeParts(options, end);
        if (joinParts(left) === joinParts(right)) return left.map((part) => ({ ...part, source: "shared" }));
        return [
            ...left.map((part) => ({ ...part, source: "startRange" })),
            { type: "literal", value: "\u2009–\u2009", source: "shared" },
            ...right.map((part) => ({ ...part, source: "endRange" })),
        ];
    };
    Object.defineProperties(DateTimeFormat.prototype, {
        format: {
            configurable: true,
            get() {
                const options = settingsOf(this, "DateTimeFormat");
                if (!options.bound) options.bound = (date) => formatDate(options, date);
                return options.bound;
            },
        },
        formatToParts: {
            configurable: true, writable: true,
            value(date) { return dateTimeParts(settingsOf(this, "DateTimeFormat"), date); },
        },
        formatRange: {
            configurable: true, writable: true,
            value(start, end) { return joinParts(dateRangeParts(settingsOf(this, "DateTimeFormat"), start, end)); },
        },
        formatRangeToParts: {
            configurable: true, writable: true,
            value(start, end) { return dateRangeParts(settingsOf(this, "DateTimeFormat"), start, end); },
        },
        resolvedOptions: {
            configurable: true, writable: true,
            value() {
                const options = settingsOf(this, "DateTimeFormat");
                const result = {
                    locale: options.locale.tag,
                    calendar: options.calendar,
                    numberingSystem: options.numberingSystem,
                    timeZone: options.zone.id,
                };
                if (options.hourCycle) {
                    result.hourCycle = options.hourCycle;
                    result.hour12 = options.hourCycle === "h11" || options.hourCycle === "h12";
                }
                if (options.dateStyle || options.timeStyle) {
                    if (options.dateStyle) result.dateStyle = options.dateStyle;
                    if (options.timeStyle) result.timeStyle = options.timeStyle;
                    return result;
                }
                for (const [name] of DATE_FIELDS) {
                    if (options.fields[name] !== undefined) result[name] = options.fields[name];
                }
                return result;
            },
        },
    });
    tag(DateTimeFormat, "Intl.DateTimeFormat");

    // ---- Relative times ----------------------------------------------------

    // Each unit's words: long (singular, plural), short (singular,
    // plural), narrow, and with `numeric: "auto"` the words for -1, 0, 1.
    const RELATIVE_UNITS = {
        year: [["year", "years"], ["yr.", "yr."], "y", ["last year", "this year", "next year"], ["last yr.", "this yr.", "next yr."]],
        quarter: [["quarter", "quarters"], ["qtr.", "qtrs."], "q", ["last quarter", "this quarter", "next quarter"], ["last qtr.", "this qtr.", "next qtr."]],
        month: [["month", "months"], ["mo.", "mo."], "mo", ["last month", "this month", "next month"], ["last mo.", "this mo.", "next mo."]],
        week: [["week", "weeks"], ["wk.", "wk."], "w", ["last week", "this week", "next week"], ["last wk.", "this wk.", "next wk."]],
        day: [["day", "days"], ["day", "days"], "d", ["yesterday", "today", "tomorrow"], ["yesterday", "today", "tomorrow"]],
        hour: [["hour", "hours"], ["hr.", "hr."], "h", [null, "this hour", null], [null, "this hour", null]],
        minute: [["minute", "minutes"], ["min.", "min."], "m", [null, "this minute", null], [null, "this minute", null]],
        second: [["second", "seconds"], ["sec.", "sec."], "s", [null, "now", null], [null, "now", null]],
    };

    // `Intl.RelativeTimeFormat`: "3 days ago", "in 2 hours", "yesterday".
    // See https://tc39.es/ecma402/#relativetimeformat-objects
    class RelativeTimeFormat {
        constructor(locales, options) {
            const locale = resolveLocale(locales);
            options = toOptions(options);
            getOption(options, "localeMatcher", ["lookup", "best fit"], "best fit");
            const numberingSystem = getOption(options, "numberingSystem", undefined, "latn");
            const style = getOption(options, "style", ["long", "short", "narrow"], "long");
            const numeric = getOption(options, "numeric", ["always", "auto"], "always");
            const number = settings.get(new NumberFormat(locale.tag));
            settings.set(this, { kind: "RelativeTimeFormat", locale, numberingSystem, style, numeric, number });
        }
        format(value, unit) {
            return joinParts(relativeParts(settingsOf(this, "RelativeTimeFormat"), value, unit));
        }
        formatToParts(value, unit) {
            return relativeParts(settingsOf(this, "RelativeTimeFormat"), value, unit);
        }
        resolvedOptions() {
            const options = settingsOf(this, "RelativeTimeFormat");
            return {
                locale: options.locale.tag,
                style: options.style,
                numeric: options.numeric,
                numberingSystem: options.numberingSystem,
            };
        }
        static supportedLocalesOf(locales) { return canonicalLocales(locales); }
    }
    tag(RelativeTimeFormat, "Intl.RelativeTimeFormat");

    const relativeParts = (options, value, unit) => {
        const number = Number(value);
        if (!Number.isFinite(number)) throw new RangeError("Invalid time value");
        const singular = String(unit).replace(/s$/, "");
        const words = RELATIVE_UNITS[singular];
        if (!words) throw new RangeError(`Invalid unit argument for format() '${unit}'`);
        const past = number < 0 || Object.is(number, -0);
        if (options.numeric === "auto" && [-1, 0, 1].includes(number) && !Object.is(number, -0)) {
            const phrase = (options.style === "long" ? words[3] : words[4])[number + 1];
            if (phrase) return [literal(phrase)];
        }
        const parts = numberParts(options.number, toValue(Math.abs(number)))
            .map((part) => ({ ...part, unit: singular }));
        const one = englishOne(...(() => {
            const integer = parts.filter((part) => part.type === "integer").map((part) => part.value).join("");
            const fraction = parts.filter((part) => part.type === "fraction").map((part) => part.value).join("");
            return [integer, fraction];
        })());
        if (options.style === "narrow") {
            const label = words[2];
            return past ? [...parts, literal(`${label} ago`)] : [literal("in "), ...parts, literal(label)];
        }
        const label = (options.style === "long" ? words[0] : words[1])[one ? 0 : 1];
        return past ? [...parts, literal(` ${label} ago`)] : [literal("in "), ...parts, literal(` ${label}`)];
    };

    // ---- Lists -------------------------------------------------------------

    // The word for "and" and "or" in some languages; English elsewhere.
    const LIST_WORDS = {
        en: ["and", "or"], de: ["und", "oder"], fr: ["et", "ou"], es: ["y", "o"], it: ["e", "o"],
        pt: ["e", "ou"], nl: ["en", "of"], sv: ["och", "eller"], da: ["og", "eller"], nb: ["og", "eller"],
        no: ["og", "eller"], pl: ["i", "lub"], ru: ["и", "или"], uk: ["і", "або"], cs: ["a", "nebo"],
    };

    // `Intl.ListFormat`: "a, b, and c".
    // See https://tc39.es/ecma402/#listformat-objects
    class ListFormat {
        constructor(locales, options) {
            const locale = resolveLocale(locales);
            options = toOptions(options);
            getOption(options, "localeMatcher", ["lookup", "best fit"], "best fit");
            const type = getOption(options, "type", ["conjunction", "disjunction", "unit"], "conjunction");
            const style = getOption(options, "style", ["long", "short", "narrow"], "long");
            settings.set(this, { kind: "ListFormat", locale, type, style });
        }
        format(list) { return joinParts(listParts(settingsOf(this, "ListFormat"), list)); }
        formatToParts(list) { return listParts(settingsOf(this, "ListFormat"), list); }
        resolvedOptions() {
            const options = settingsOf(this, "ListFormat");
            return { locale: options.locale.tag, type: options.type, style: options.style };
        }
        static supportedLocalesOf(locales) { return canonicalLocales(locales); }
    }
    tag(ListFormat, "Intl.ListFormat");

    const listParts = (options, list) => {
        const items = [];
        if (list !== undefined) {
            for (const item of list) {
                if (typeof item !== "string") throw new TypeError("Iterable yielded a value which is not a string");
                items.push(item);
            }
        }
        const { type, style, locale } = options;
        const english = locale.language === "en";
        const [and, or] = LIST_WORDS[locale.language] || LIST_WORDS.en;
        // English in the US puts a comma before the last "and"; British
        // English and other languages don't.
        const serial = english && regionOf(locale) !== "GB" && regionOf(locale) !== "IN";
        let between = ", ";
        let pair;
        let last;
        if (type === "unit") {
            between = style === "narrow" ? " " : ", ";
            pair = between;
            last = between;
        } else {
            const word = type === "disjunction" ? or : (style === "long" || !english ? and : style === "short" ? "&" : null);
            if (word === null) {
                pair = ", ";
                last = ", ";
            } else {
                pair = ` ${word} `;
                last = serial ? `, ${word} ` : ` ${word} `;
            }
        }
        const parts = [];
        items.forEach((item, index) => {
            if (index > 0) {
                const separator = items.length === 2 ? pair : index === items.length - 1 ? last : between;
                parts.push(literal(separator));
            }
            parts.push({ type: "element", value: item });
        });
        return parts;
    };

    // ---- Comparing strings ---------------------------------------------------

    // Breaks a string into collation elements, a simple form of the Unicode
    // Collation Algorithm: each base character gets a primary weight
    // (spaces, then punctuation, symbols, digits, letters), its accents a
    // secondary one, and its case a tertiary one. With `numeric`, a run of
    // digits is one element weighed by its value.
    // See https://www.unicode.org/reports/tr10/
    const EXPANSIONS = { "ß": "ss", "æ": "ae", "Æ": "AE", "œ": "oe", "Œ": "OE", "ĳ": "ij", "ﬁ": "fi", "ﬂ": "fl" };
    const ACCENTED_BASES = { "ø": "o\u0338", "Ø": "O\u0338", "đ": "d\u0335", "Đ": "D\u0335", "ł": "l\u0337", "Ł": "L\u0337", "ı": "i\u0307" };
    const MARK = /\p{M}/u;
    const collationElements = (text, numeric, ignorePunctuation) => {
        let normalized = String(text).normalize("NFD");
        normalized = normalized.replace(/[ßæÆœŒĳﬁﬂøØđĐłŁı]/g, (found) => EXPANSIONS[found] || ACCENTED_BASES[found]);
        const elements = [];
        const characters = Array.from(normalized);
        for (let index = 0; index < characters.length; index++) {
            const character = characters[index];
            if (MARK.test(character)) {
                if (elements.length) elements[elements.length - 1].accents += character;
                continue;
            }
            if (numeric && /\d/.test(character)) {
                let run = character;
                while (index + 1 < characters.length && /\d/.test(characters[index + 1])) run += characters[++index];
                elements.push({ group: 4, number: run.replace(/^0+(?=\d)/, ""), base: 0, accents: "", upper: false });
                continue;
            }
            const lower = character.toLowerCase();
            let group = 6;
            if (/\s/.test(character)) group = 1;
            else if (/\p{P}/u.test(character)) group = 2;
            else if (/\p{S}/u.test(character)) group = 3;
            else if (/\p{N}/u.test(character)) group = 4;
            else if (/\p{L}/u.test(character)) group = 5;
            if (ignorePunctuation && group <= 2) continue;
            elements.push({
                group,
                number: null,
                base: lower.codePointAt(0),
                accents: "",
                upper: character !== lower,
            });
        }
        return elements;
    };
    const sign = (number) => (number < 0 ? -1 : number > 0 ? 1 : 0);
    const comparePrimary = (left, right) => {
        if (left.group !== right.group) return left.group - right.group;
        if (left.number !== null && right.number !== null) {
            if (left.number.length !== right.number.length) return left.number.length - right.number.length;
            return left.number < right.number ? -1 : left.number > right.number ? 1 : 0;
        }
        return left.base - right.base;
    };
    const compareLevels = (left, right, options) => {
        const count = Math.min(left.length, right.length);
        for (let index = 0; index < count; index++) {
            const difference = comparePrimary(left[index], right[index]);
            if (difference) return sign(difference);
        }
        if (left.length !== right.length) return sign(left.length - right.length);
        const { sensitivity, caseFirst } = options;
        if (sensitivity === "accent" || sensitivity === "variant") {
            for (let index = 0; index < count; index++) {
                const a = left[index].accents;
                const b = right[index].accents;
                if (a !== b) return a < b ? -1 : 1;
            }
        }
        if (sensitivity === "case" || sensitivity === "variant") {
            for (let index = 0; index < count; index++) {
                if (left[index].upper !== right[index].upper) {
                    const upperFirst = caseFirst === "upper";
                    return left[index].upper === upperFirst ? -1 : 1;
                }
            }
        }
        return 0;
    };

    // `Intl.Collator`: compares strings the way people sort them, so "a"
    // comes before "B", and with `numeric` "z9" before "z10".
    // See https://tc39.es/ecma402/#collator-objects
    function Collator(locales, options) {
        if (!new.target) return new Collator(locales, options);
        const locale = resolveLocale(locales);
        options = toOptions(options);
        const usage = getOption(options, "usage", ["sort", "search"], "sort");
        getOption(options, "localeMatcher", ["lookup", "best fit"], "best fit");
        const collation = getOption(options, "collation", undefined, "default");
        const numeric = getOption(options, "numeric", undefined, locale.keywords.kn === "" || locale.keywords.kn === "true");
        const caseFirst = getOption(options, "caseFirst", ["upper", "lower", "false"],
            ["upper", "lower"].includes(locale.keywords.kf) ? locale.keywords.kf : "false");
        const sensitivity = getOption(options, "sensitivity", ["base", "accent", "case", "variant"], "variant");
        const ignorePunctuation = getOption(options, "ignorePunctuation", undefined, false);
        settings.set(this, {
            kind: "Collator",
            locale, usage, collation, numeric, caseFirst, sensitivity, ignorePunctuation,
            bound: null,
        });
    }
    const compareStrings = (options, left, right) => {
        const a = String(left);
        const b = String(right);
        if (a === b) return 0;
        return compareLevels(
            collationElements(a, options.numeric, options.ignorePunctuation),
            collationElements(b, options.numeric, options.ignorePunctuation),
            options,
        );
    };
    Object.defineProperties(Collator.prototype, {
        compare: {
            configurable: true,
            get() {
                const options = settingsOf(this, "Collator");
                if (!options.bound) options.bound = (left, right) => compareStrings(options, left, right);
                return options.bound;
            },
        },
        resolvedOptions: {
            configurable: true, writable: true,
            value() {
                const options = settingsOf(this, "Collator");
                return {
                    locale: options.locale.tag,
                    usage: options.usage,
                    sensitivity: options.sensitivity,
                    ignorePunctuation: options.ignorePunctuation,
                    collation: options.collation,
                    numeric: options.numeric,
                    caseFirst: options.caseFirst,
                };
            },
        },
    });
    tag(Collator, "Intl.Collator");

    // ---- Splitting text ------------------------------------------------------

    // Grapheme clusters, the characters a reader sees: a letter with its
    // accents, an emoji with its skin tone or joined emoji, a flag's two
    // letters. A simple form of Unicode's rules.
    // See https://www.unicode.org/reports/tr29/#Grapheme_Cluster_Boundaries
    const EXTEND = /[\p{M}\u200d\ufe00-\ufe0f\u{1f3fb}-\u{1f3ff}\u{e0020}-\u{e007f}]/u;
    const PICTOGRAPHIC = /\p{Extended_Pictographic}/u;
    const REGIONAL = /[\u{1f1e6}-\u{1f1ff}]/u;
    const graphemes = (text) => {
        const clusters = [];
        let current = "";
        let regionals = 0;
        let previous = "";
        for (const character of text) {
            let join = false;
            if (current) {
                if (previous === "\r" && character === "\n") join = true;
                else if (EXTEND.test(character)) join = true;
                else if (previous === "\u200d" && PICTOGRAPHIC.test(character)) join = true;
                else if (REGIONAL.test(character) && regionals % 2 === 1) join = true;
            }
            if (!join) {
                if (current) clusters.push(current);
                current = "";
                regionals = 0;
            }
            current += character;
            if (REGIONAL.test(character)) regionals++;
            previous = character;
        }
        if (current) clusters.push(current);
        return clusters;
    };

    // Words: runs of letters and digits, with apostrophes and dots inside
    // ("don't", "3.14") and runs of spaces kept together; each other
    // character on its own. Chinese and Japanese characters are a word each,
    // where browsers use a dictionary.
    // See https://www.unicode.org/reports/tr29/#Word_Boundaries
    const wordKind = (cluster) => {
        if (/^[\p{Script=Han}\p{Script=Hiragana}]/u.test(cluster)) return "ideograph";
        if (/^[\p{L}\p{N}_]/u.test(cluster)) return "word";
        if (/^[ \t\u00a0\u2000-\u200a\u202f\u205f\u3000]/.test(cluster)) return "space";
        return "other";
    };
    const words = (text) => {
        const clusters = graphemes(text);
        const segments = [];
        let index = 0;
        while (index < clusters.length) {
            const kind = wordKind(clusters[index]);
            let segment = clusters[index++];
            if (kind === "word") {
                while (index < clusters.length) {
                    if (wordKind(clusters[index]) === "word") {
                        segment += clusters[index++];
                    } else if (/^['’.:·,]$/.test(clusters[index]) && index + 1 < clusters.length
                        && wordKind(clusters[index + 1]) === "word"
                        && (clusters[index] !== "," || (/\d$/.test(segment) && /^\d/.test(clusters[index + 1])))
                        && (clusters[index] !== ":" || !/\d$/.test(segment))) {
                        segment += clusters[index++] + clusters[index++];
                    } else {
                        break;
                    }
                }
            } else if (kind === "space") {
                while (index < clusters.length && wordKind(clusters[index]) === "space") segment += clusters[index++];
            }
            segments.push({ segment, wordLike: kind === "word" || kind === "ideograph" });
        }
        return segments;
    };

    // Sentences: up to and including a ".", "?" or "!" (with closing quotes
    // and brackets) and the spaces after it, unless a "." is followed by a
    // lowercase word, as in "e.g. this".
    // See https://www.unicode.org/reports/tr29/#Sentence_Boundaries
    const sentences = (text) => {
        const segments = [];
        const ending = /[.?!。？！]+["'”’)\]]*[\s\u00a0]+|[\n\u2029]+|[.?!。？！]+["'”’)\]]*$/gu;
        let start = 0;
        let match;
        while ((match = ending.exec(text)) !== null) {
            const end = match.index + match[0].length;
            const next = text.slice(end);
            if (/^[.]/.test(match[0]) && !/[?!]/.test(match[0]) && /^\p{Ll}/u.test(next)) continue;
            if (end > start) segments.push({ segment: text.slice(start, end) });
            start = end;
            if (match[0].length === 0) ending.lastIndex++;
        }
        if (start < text.length) segments.push({ segment: text.slice(start) });
        return segments;
    };

    // `Intl.Segmenter`: splits text into characters, words or sentences.
    // See https://tc39.es/ecma402/#segmenter-objects
    class Segmenter {
        constructor(locales, options) {
            const locale = resolveLocale(locales);
            options = toOptions(options);
            getOption(options, "localeMatcher", ["lookup", "best fit"], "best fit");
            const granularity = getOption(options, "granularity", ["grapheme", "word", "sentence"], "grapheme");
            settings.set(this, { kind: "Segmenter", locale, granularity });
        }
        segment(input) {
            const options = settingsOf(this, "Segmenter");
            const text = String(input);
            let list;
            if (options.granularity === "grapheme") list = graphemes(text).map((segment) => ({ segment }));
            else if (options.granularity === "word") list = words(text);
            else list = sentences(text);
            let index = 0;
            const data = list.map((item) => {
                const entry = { segment: item.segment, index, input: text };
                if (options.granularity === "word") entry.isWordLike = item.wordLike;
                index += item.segment.length;
                return entry;
            });
            return new Segments(data);
        }
        resolvedOptions() {
            const options = settingsOf(this, "Segmenter");
            return { locale: options.locale.tag, granularity: options.granularity };
        }
        static supportedLocalesOf(locales) { return canonicalLocales(locales); }
    }
    tag(Segmenter, "Intl.Segmenter");

    // What `segment` gives: the segments, to loop over or search by index.
    const segmentLists = new WeakMap();
    class Segments {
        constructor(data) { segmentLists.set(this, data); }
        containing(index) {
            const data = segmentLists.get(this);
            const position = index === undefined ? 0 : Math.trunc(Number(index)) || 0;
            const found = data.find((item) => position >= item.index && position < item.index + item.segment.length);
            return found ? { ...found } : undefined;
        }
        [Symbol.iterator]() {
            return segmentLists.get(this).map((item) => ({ ...item }))[Symbol.iterator]();
        }
    }

    // ---- Names -----------------------------------------------------------------

    const REGION_NAMES = {
        US: "United States", GB: "United Kingdom", CA: "Canada", AU: "Australia", NZ: "New Zealand",
        IE: "Ireland", IN: "India", DE: "Germany", FR: "France", ES: "Spain", IT: "Italy", PT: "Portugal",
        NL: "Netherlands", BE: "Belgium", CH: "Switzerland", AT: "Austria", SE: "Sweden", NO: "Norway",
        DK: "Denmark", FI: "Finland", PL: "Poland", CZ: "Czechia", RU: "Russia", UA: "Ukraine",
        GR: "Greece", TR: "Turkey", JP: "Japan", CN: "China", KR: "South Korea", TW: "Taiwan",
        HK: "Hong Kong SAR China", SG: "Singapore", BR: "Brazil", MX: "Mexico", AR: "Argentina",
        ZA: "South Africa", EG: "Egypt", IL: "Israel", AE: "United Arab Emirates", SA: "Saudi Arabia",
        ID: "Indonesia", TH: "Thailand", VN: "Vietnam", PH: "Philippines", MY: "Malaysia", NG: "Nigeria",
        KE: "Kenya", "419": "Latin America", "001": "world", "150": "Europe",
    };
    const LANGUAGE_NAMES = {
        en: "English", de: "German", fr: "French", es: "Spanish", it: "Italian", pt: "Portuguese",
        nl: "Dutch", ru: "Russian", uk: "Ukrainian", pl: "Polish", cs: "Czech", sk: "Slovak",
        sv: "Swedish", nb: "Norwegian Bokmål", no: "Norwegian", da: "Danish", fi: "Finnish",
        ja: "Japanese", zh: "Chinese", ko: "Korean", tr: "Turkish", ar: "Arabic", he: "Hebrew",
        hi: "Hindi", th: "Thai", vi: "Vietnamese", id: "Indonesian", el: "Greek", hu: "Hungarian",
        ro: "Romanian", bg: "Bulgarian", hr: "Croatian", sr: "Serbian", ca: "Catalan", fa: "Persian",
        bn: "Bangla", ms: "Malay", la: "Latin", eo: "Esperanto",
    };
    const SCRIPT_NAMES = {
        Latn: "Latin", Cyrl: "Cyrillic", Grek: "Greek", Arab: "Arabic", Hebr: "Hebrew", Hans: "Simplified Han",
        Hant: "Traditional Han", Jpan: "Japanese", Kore: "Korean", Deva: "Devanagari", Thai: "Thai",
    };
    const FIELD_NAMES = {
        era: "era", year: "year", quarter: "quarter", month: "month", weekOfYear: "week", weekday: "day of the week",
        day: "day", dayPeriod: "AM/PM", hour: "hour", minute: "minute", second: "second", timeZoneName: "time zone",
    };
    const DIALECT_NAMES = {
        "en-US": "American English", "en-GB": "British English", "en-AU": "Australian English",
        "en-CA": "Canadian English", "pt-BR": "Brazilian Portuguese", "pt-PT": "European Portuguese",
        "es-ES": "European Spanish", "es-MX": "Mexican Spanish", "es-419": "Latin American Spanish",
        "fr-CA": "Canadian French", "fr-CH": "Swiss French", "de-AT": "Austrian German",
        "de-CH": "Swiss High German", "nl-BE": "Flemish", "zh-Hans": "Simplified Chinese",
        "zh-Hant": "Traditional Chinese",
    };
    const titleCase = (text) => text.replace(/(^|\s)(\p{Ll})/gu, (_, space, letter) => space + letter.toUpperCase());

    // `Intl.DisplayNames`: the English names of regions, languages,
    // scripts and currencies.
    // See https://tc39.es/ecma402/#intl-displaynames-objects
    class DisplayNames {
        constructor(locales, options) {
            const locale = resolveLocale(locales);
            options = toOptions(options);
            getOption(options, "localeMatcher", ["lookup", "best fit"], "best fit");
            const style = getOption(options, "style", ["narrow", "short", "long"], "long");
            const type = getOption(options, "type", ["language", "region", "script", "currency", "calendar", "dateTimeField"], undefined);
            if (type === undefined) throw new TypeError("Required option 'type' is missing");
            const fallback = getOption(options, "fallback", ["code", "none"], "code");
            const languageDisplay = getOption(options, "languageDisplay", ["dialect", "standard"], "dialect");
            settings.set(this, { kind: "DisplayNames", locale, style, type, fallback, languageDisplay });
        }
        of(code) {
            const options = settingsOf(this, "DisplayNames");
            const text = String(code);
            let name;
            if (options.type === "region") {
                if (!/^([a-z]{2}|\d{3})$/i.test(text)) throw new RangeError("invalid_argument");
                name = REGION_NAMES[text.toUpperCase()];
            } else if (options.type === "language") {
                const parsed = parseTag(text);
                const language = LANGUAGE_NAMES[parsed.language];
                if (language) {
                    const extras = [parsed.script && SCRIPT_NAMES[parsed.script], parsed.region && REGION_NAMES[parsed.region]]
                        .filter((extra) => extra);
                    name = extras.length ? `${language} (${extras.join(", ")})` : language;
                    const dialect = DIALECT_NAMES[baseName({ ...parsed, variants: [] })];
                    if (options.languageDisplay === "dialect" && dialect) name = dialect;
                }
            } else if (options.type === "script") {
                if (!/^[a-z]{4}$/i.test(text)) throw new RangeError("invalid_argument");
                name = SCRIPT_NAMES[text[0].toUpperCase() + text.slice(1).toLowerCase()];
            } else if (options.type === "currency") {
                if (!/^[a-z]{3}$/i.test(text)) throw new RangeError("invalid_argument");
                const known = CURRENCIES[text.toUpperCase()];
                name = known && titleCase(known[2]);
            } else if (options.type === "calendar") {
                name = { gregory: "Gregorian Calendar", iso8601: "ISO-8601 Calendar" }[text];
            } else {
                if (!FIELD_NAMES[text]) throw new RangeError("invalid_argument");
                name = FIELD_NAMES[text];
            }
            if (name !== undefined) return name;
            if (options.fallback === "none") return undefined;
            return options.type === "region" || options.type === "currency" ? text.toUpperCase() : text;
        }
        resolvedOptions() {
            const options = settingsOf(this, "DisplayNames");
            const result = { locale: options.locale.tag, style: options.style, type: options.type, fallback: options.fallback };
            if (options.type === "language") result.languageDisplay = options.languageDisplay;
            return result;
        }
        static supportedLocalesOf(locales) { return canonicalLocales(locales); }
    }
    tag(DisplayNames, "Intl.DisplayNames");

    // ---- Locale objects ----------------------------------------------------------

    // The extension keywords Intl.Locale has properties for.
    const LOCALE_KEYWORDS = [
        ["calendar", "ca"], ["caseFirst", "kf"], ["collation", "co"], ["hourCycle", "hc"],
        ["numberingSystem", "nu"], ["numeric", "kn"],
    ];

    // `Intl.Locale`: a language tag taken apart.
    // See https://tc39.es/ecma402/#locale-objects
    class Locale {
        constructor(tag, options) {
            if (tag === undefined) throw new TypeError("First argument to Intl.Locale constructor can't be empty or missing");
            const parsed = parseTag(tag instanceof Locale ? tag.toString() : tag);
            options = toOptions(options);
            for (const [name, pattern] of [["language", /^([a-z]{2,3}|[a-z]{5,8})$/i], ["script", /^[a-z]{4}$/i], ["region", /^([a-z]{2}|\d{3})$/i]]) {
                if (options[name] !== undefined) {
                    const value = String(options[name]);
                    if (!pattern.test(value)) throw new RangeError(`Incorrect locale information provided`);
                    parsed[name] = name === "language" ? value.toLowerCase()
                        : name === "script" ? value[0].toUpperCase() + value.slice(1).toLowerCase()
                            : value.toUpperCase();
                }
            }
            for (const [name, key] of LOCALE_KEYWORDS) {
                if (options[name] !== undefined) parsed.keywords[key] = String(options[name]);
            }
            settings.set(this, { kind: "Locale", ...parsed });
        }
        get language() { return settingsOf(this, "Locale").language; }
        get script() { return settingsOf(this, "Locale").script; }
        get region() { return settingsOf(this, "Locale").region; }
        get baseName() { return baseName(settingsOf(this, "Locale")); }
        get calendar() { return settingsOf(this, "Locale").keywords.ca; }
        get caseFirst() { return settingsOf(this, "Locale").keywords.kf; }
        get collation() { return settingsOf(this, "Locale").keywords.co; }
        get hourCycle() { return settingsOf(this, "Locale").keywords.hc; }
        get numberingSystem() { return settingsOf(this, "Locale").keywords.nu; }
        get numeric() {
            const value = settingsOf(this, "Locale").keywords.kn;
            return value === "" || value === "true";
        }
        // Fills in the likely script and region: "en" is "en-Latn-US".
        maximize() {
            const parts = settingsOf(this, "Locale");
            return new Locale(baseName({
                ...parts,
                script: parts.script || LIKELY_SCRIPTS[parts.language] || "Latn",
                region: parts.region || LIKELY_REGIONS[parts.language] || "US",
            }) + this.toString().slice(this.baseName.length));
        }
        // Drops the script and region where they are the likely ones.
        minimize() {
            const parts = settingsOf(this, "Locale");
            const script = parts.script === (LIKELY_SCRIPTS[parts.language] || "Latn") ? undefined : parts.script;
            const region = parts.region === LIKELY_REGIONS[parts.language] ? undefined : parts.region;
            return new Locale(baseName({ ...parts, script, region }) + this.toString().slice(this.baseName.length));
        }
        toString() {
            const parts = settingsOf(this, "Locale");
            const keywords = Object.keys(parts.keywords).sort()
                .map((key) => (parts.keywords[key] && parts.keywords[key] !== "true" ? `${key}-${parts.keywords[key]}` : key));
            return baseName(parts) + (keywords.length ? `-u-${keywords.join("-")}` : "");
        }
        toJSON() { return this.toString(); }
    }
    tag(Locale, "Intl.Locale");

    // ---- The Intl object ---------------------------------------------------------

    for (const constructor of [NumberFormat, DateTimeFormat, Collator]) {
        Object.defineProperty(constructor, "supportedLocalesOf", {
            configurable: true, writable: true,
            value: (locales) => canonicalLocales(locales),
        });
    }
    const SUPPORTED_VALUES = {
        calendar: ["gregory"],
        collation: ["default"],
        currency: Object.keys(CURRENCIES).sort(),
        numberingSystem: ["latn"],
        timeZone: [...Object.keys(ZONES)].sort(),
        unit: Object.keys(UNITS).sort(),
    };
    const Intl = {};
    const members = {
        Collator, DateTimeFormat, DisplayNames, ListFormat, Locale, NumberFormat, PluralRules,
        RelativeTimeFormat, Segmenter,
        getCanonicalLocales: (locales) => canonicalLocales(locales),
        supportedValuesOf: (key) => {
            const values = SUPPORTED_VALUES[String(key)];
            if (!values) throw new RangeError(`Invalid key : ${key}`);
            return [...values];
        },
    };
    for (const [name, value] of Object.entries(members)) {
        Object.defineProperty(Intl, name, { value, writable: true, configurable: true });
    }
    Object.defineProperty(Intl, Symbol.toStringTag, { value: "Intl", configurable: true });
    Object.defineProperty(globalThis, "Intl", { value: Intl, writable: true, configurable: true });

    // ---- The built-in locale methods -------------------------------------------

    // Number, BigInt, Date and String's locale methods, which QuickJS gives
    // without a locale, now go through Intl. A formatter is kept for calls
    // without arguments, which are most of them.
    let plainNumbers = null;
    let plainCollator = null;
    const method = (target, name, value, length = 0) => {
        Object.defineProperty(value, "length", { value: length, configurable: true });
        Object.defineProperty(target, name, { value, writable: true, configurable: true });
    };
    method(Number.prototype, "toLocaleString", {
        toLocaleString(locales, options) {
            const value = Number.prototype.valueOf.call(this);
            if (locales === undefined && options === undefined) {
                plainNumbers = plainNumbers || new NumberFormat();
                return plainNumbers.format(value);
            }
            return new NumberFormat(locales, options).format(value);
        },
    }.toLocaleString);
    method(BigInt.prototype, "toLocaleString", {
        toLocaleString(locales, options) {
            return new NumberFormat(locales, options).format(BigInt.prototype.valueOf.call(this));
        },
    }.toLocaleString);
    const dateMethod = (name, required, defaults) => {
        method(Date.prototype, name, {
            [name](locales, options) {
                const time = Date.prototype.getTime.call(this);
                if (Number.isNaN(time)) return "Invalid Date";
                const formatter = Object.create(DateTimeFormat.prototype);
                setUpDateTimeFormat(formatter, locales, options, required, defaults);
                return formatDate(settings.get(formatter), time);
            },
        }[name]);
    };
    dateMethod("toLocaleString", "any", "all");
    dateMethod("toLocaleDateString", "date", "date");
    dateMethod("toLocaleTimeString", "time", "time");
    method(String.prototype, "localeCompare", {
        localeCompare(that, locales, options) {
            if (this === null || this === undefined) throw new TypeError("String.prototype.localeCompare called on null or undefined");
            if (locales === undefined && options === undefined) {
                plainCollator = plainCollator || new Collator();
                return plainCollator.compare(String(this), that);
            }
            return new Collator(locales, options).compare(String(this), that);
        },
    }.localeCompare, 1);
})
