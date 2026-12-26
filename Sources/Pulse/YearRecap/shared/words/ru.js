import { year } from "../data.js";
import { thousands, plural, trim as places } from "../figures.js";
const MONTHS = ["январь", "февраль", "март", "апрель", "май", "июнь", "июль", "август", "сентябрь", "октябрь", "ноябрь", "декабрь"], OF = ["января", "февраля", "марта", "апреля", "мая", "июня", "июля", "августа", "сентября", "октября", "ноября", "декабря"], IN = ["январе", "феврале", "марте", "апреле", "мае", "июне", "июле", "августе", "сентябре", "октябре", "ноябре", "декабре"], IN_MONTH = (m) => `в ${IN[m]}`;
const DAY = ["понедельник", "вторник", "среда", "четверг", "пятница", "суббота", "воскресенье"], ON = ["по понедельникам", "по вторникам", "по средам", "по четвергам", "по пятницам", "по субботам", "по воскресеньям"];
/** Thousands are set apart by a space that does not break, a fraction by a comma. */
const group = (v) => Math.round(v).toLocaleString("en-US").replaceAll(",", "\u00a0"), trim = (v, n) => places(v, n).replace(".", ",");
const days = (n) => `${group(n)} ${plural(n, "день", "дня", "дней")}`, sessions = (n) => `${group(n)} ${plural(n, "сессия", "сессии", "сессий")}`;
const words = {
  group, money: (v) => `${v < 10 ? v.toFixed(2).replace(".", ",") : group(v)}\u00a0$`,
  weekdays: DAY, weekday: ["Пн", "Вт", "Ср", "Чт", "Пт", "Сб", "Вс"],
  figure: (v) => { const [n, unit] = thousands(v); return [n.replaceAll(",", "\u00a0").replace(".", ","), unit]; }, join: (n, u) => `${n}${u}`,
  date: (x) => `${x.d} ${OF[x.m]}`, month: (m) => MONTHS[m].slice(0, 3), days, times: (n) => group(n),
  ratio: (v) => v < 10 ? trim(v, 1) : group(v), multiple: (v) => `${words.ratio(v)}×`, longDate: (x) => `${words.date(x)}, ${DAY[x.weekday]}`,
  hour: (h) => [`${h}:00`], span: ({ from, to }) => `с ${from}:00 до ${to}:00`,
  html: "ru", start: "Смотреть", sound: "Лучше со звуком", soundLabel: "Звук", goesOn: "Можно не выбирать: показ продолжится сам", share: "Копировать", theme: "Другой цвет", summary: "‹ К итогам", replay: "Сначала", copied: "Изображение скопировано", failed: "Не удалось скопировать изображение", letter: "Вам письмо",
  title: ["Ваш", "год", "с ИИ"], subtitle: "Pulse. Год в обзоре", covers: (a, b, running) => running ? `По ${words.date(b)} ${year}` : `${words.date(a)} – 31 декабря ${year}`,
  total: "Столько токенов — вы и ИИ", compared: (y) => `В среднем за день, к ${y} году`, parts: ["Чтение кэша", "Запись в кэш", "Новый ввод", "Вывод модели"],
  perYear: (y) => `${y}, за день`, yearBefore: (y, n) => `${y} год, ${days(n)}`, perDay: "В среднем за день", perMinute: "За минуту", sessions: "Сессии",
  came: (n) => ["Из", days(n)], cameDays: (n) => `активных ${group(n)}`, busiest: "Самый активный день", usedShare: "дней с расходом", streak: "Дней подряд, рекорд", perActive: "За активный день", legend: "Одна линия — один день; чем толще, тем больше расход",
  best: { sessions: (n) => n ? `Сессии; обычно ${n}` : "Сессии", cost: "Оценка по ценам API", over: "К среднему дню", hour: "Самый активный час", from: (name) => `Доля ${name}`, project: "Основной проект" }, scrub: "Зажмите штрихкод и ведите в сторону, чтобы увидеть любой день", none: "Расхода не было",
  lead: (n) => [`${n} ${plural(n, "месяц", "месяца", "месяцев")}`, "лидер —"], leadIs: (name) => [name], leadLine: (list) => list.map(([name, n]) => `${name} ${n} мес.`).join(", "), tiles: "Чем крупнее знак, тем больше расход; процент — доля лидера за месяц", idle: "Без расхода", unknown: "Нет записей",
  oclock: (h) => `${h}:00`, ofDay: "расхода за день", youPeak: (h) => [[`${h}:00 —`], ["ваш пик"]], within: (core) => words.span(core), quarters: ["Ночь, 0–6", "Утро, 6–12", "День, 12–18", "Вечер, 18–24"],
  weekdayTop: (w, v) => `Больше всего — ${ON[w]}, в среднем ${v} токенов; чем крупнее круг, тем больше`,
  latest: (x, minute) => `${words.longDate(x)}, ${minute < 1440 ? "поздний вечер" : minute < 1740 ? "ночь" : "утро после бессонной ночи"}: рекорд года`, night: "Расход за ту ночь", lasted: (h) => `${trim(h, 1)} ч`, since: (h) => `Начиная с ${h}:00`, nights: (n) => `Ночей с работой за полночь: ${group(n)}`,
  askLate: "Угадайте: до какого часа длилась самая поздняя ночь?", askBack: "Угадайте: во сколько раз окупилась подписка?", right: "Верно", wrong: (s) => `Ваш ответ: ${s}`, score: "Верно",
  ahead: ["впереди всех"], modelMonth: (n, m) => `${days(n)}, больше всего ${IN_MONTH(m)}`, estimate: "Суммы оценены по ценам API",
  toolLine: (n, v, m) => `${days(n)}, ${v} токенов, пик ${IN_MONTH(m)}`, toolShort: (share, n) => `${share}, ${days(n)}`, tall: "Чем выше название, тем больше расход", together: "С двумя и больше", kinds: (n) => group(n), toolCount: "Инструменты", began: (name) => `Начало работы с ${name}`,
  year: "Что вы создавали", making: ["в этом году?"], mostOn: "Главный проект", projectIs: (name) => ["года —", name], projectLine: (s, n) => `${sessions(s)}, ${days(n)}`, projects: (n, rest, share, none) => (rest > 0 ? `Проектов с ИИ за год: ${n}; на остальные ${rest} пришлось ${share}` : `Проектов с ИИ за год: ${n}`) + (none ? `; вне проектов — ${none}` : ""),
  route: (n) => [`Линия ${year}:`, `${n} ${plural(n, "станция", "станции", "станций")}`], halves: (a, b) => `Первая половина токенов — ${days(a)}, вторая — ${days(b)}`,
  stop: { first: (x) => ["Первый день года с ИИ", x.name ? `Начали с проекта ${x.name}` : "С него всё началось"], tokens: (x, v, d) => [`Всего ${v} токенов`, `${d}-й день года`], model: (x) => [`Впервые ${x.name}`, `Лидер месяца ${IN_MONTH(x.month)}`], tool: (x) => [`Впервые ${x.name}`, "Ещё один инструмент"], sessions: (x) => [`Сессия № ${group(x.count)}`, "Считая с начала года"], longest: (x, v) => ["Самая большая сессия", x.name ? `${v} токенов, ${x.name}` : `${v} токенов`] },
  paidOnce: "Оплачено один раз,", paid: (running) => running ? "Подписки с начала года" : "Подписки за год", back: (v) => `использовано ${trim(v, 1)}×`, multipleUnit: "×", spent: (partial, running) => partial ? "По ценам API; у части моделей нет цены" : running ? "Расход с начала года по ценам API" : "Расход за год по ценам API", saved: "Сэкономил кэш", hit: "Из кэша", activeCost: "За активный день", perMillion: "За млн токенов",
  youAre: "Ваш тип", personas: { nightOwl: "Сова", earlyBird: "Жаворонок", dayShift: "Дневная смена", allDay: "Разное время" }, personaLine: (share, core) => `${share} расхода пришлось на время ${words.span(core)}`, spreadLine: (share, core) => `В разное время; больше всего ${words.span(core)}: ${share}`, plainLine: (n, v) => `За ${days(n)} вы и ИИ израсходовали ${v} токенов`,
  card: { tokens: "Токены", days: "Активные дни", sessions: "Сессии", streak: "Рекорд подряд", late: "Самая поздняя ночь", back: "Расход к подписке", cost: "Оценка по ценам API", projects: "Проекты", models: "Модели", tools: "Инструменты" }, rows: ["Модель", "Инструмент", "Проект"],
  holiday: { lunarNewYearsEve: "Канун лунного Нового года", newYearsDay: "1 января", christmas: "Западное Рождество", on: (name) => [`${name}`], too: ["вы тоже были здесь."], used: "Токенов за этот день" },
  away: { gap: (n) => ["Пауза", `${n}`, plural(n, "день", "дня", "дней")], line: (n) => `После паузы в ${days(n)}`, date: (x) => [words.date(x)], back: ["вы вернулись."], quiet: "Без расхода", after: "Активных дней после паузы" },
  weekend: { free: (n) => ["Выходные:"], kept: (whole) => [whole ? "все — для себя." : "время для себя."], count: (n) => `${n}`, name: (whole, all) => whole ? "Выходных, все без расхода" : `Выходных без расхода, всего ${all}`, week: "Активных будних дней" },
  one: { only: ["Весь год —", "только"], days: "С расходом", months: (n) => `${n} ${plural(n, "месяц", "месяца", "месяцев")}`, steady: "Каждый месяц года", used: "С расходом" },
  robots: { controller: "геймпад", barbell: "штанга", mug: "кружка", lightbulb: "лампочка", chat: "облачко реплики", sprout: "росток", "watering-can": "лейка", book: "книга", brain: "мозг", bull: "бык", bunny: "кролик", camera: "фотоаппарат", cat: "кот", cloud: "облако", egg: "яйцо", ghost: "привидение", magnifier: "лупа", "paint-brush": "кисть", palette: "палитра", rocket: "ракета", shield: "щит", star: "звезда", "witch-hat": "шляпа ведьмы" },
  mayDraw: "??% находка",
  eggs: {
    pixel: { tier: "Особая находка", name: "пиксели", drew: "Поздравляем: вам выпал пиксельный стиль, один из десяти", words: ["Пикселей меньше,", "удачи больше."] },
    glow: { tier: "Особая находка", name: "светлячок", drew: "Поздравляем: вам выпал цвет, который светится в темноте", words: ["Свет погас,", "удача зажглась."] },
    gold: { tier: "Редкая находка", name: "золото", drew: "Поздравляем: вам выпало редкое золото", words: ["Золото всегда блестит.", "Сегодня — для вас."] },
    rainbow: { tier: "Тайная находка", name: "радуга", drew: "Поздравляем: вам выпала радуга, одна из ста", words: ["Из всех случайностей", "эта выбрала вас."] },
    faded: { tier: "Пониженная находка", name: "радужный контур", drew: "Увы, радугу понизили. Зато такая находка ещё реже", words: ["Радуга ушла,", "контур остался."] },
  },
  odds: () => "Базовый шанс", falling: "Шанс понижения", turned: (from, to) => `Поздравляем, находка изменилась: ${from} → ${to}`, turning: () => "Шанс превращения", drawn: (egg, robot) => egg ? `${robot} (${egg})` : robot, once: (egg, robot, n) => `Именно эта пара (${robot}, ${egg}): 1 из ${group(n)}`,
  photo: { wait: ["Не уходите:", "ещё общее фото"], centre: "В центре", title: (y) => `Общее фото ${y} года`, whose: (whose) => `В центре — ваш робот: ${whose}`, found: "Вы дождались", hidden: "Это скрытый финал обзора года" },
};
export default words;
