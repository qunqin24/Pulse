// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// One rate-limit window exactly as a provider reports it.
///
/// Everything here comes from the provider — Pulse never derives a percentage
/// of its own, because the token budgets behind these limits aren't published
/// and any guess would be presented as fact.
extension UsageWindow {
    /// Whether this window has **unambiguously** turned over since it was last
    /// seen live at `fraction`, with `resetsAt` as its reset time then.
    ///
    /// The rule the reset notification is built on, kept here because two
    /// things now ask the question — the notification, and the rail's animated
    /// mark, which celebrates a reset. One rule, one place; the alternative is
    /// two copies drifting until the mark celebrates something the
    /// notification would not mention.
    ///
    /// A figure that *fell* is not enough on its own: a rolling window —
    /// Kimi's week, which can reset anywhere inside it — slides down a few
    /// points at a time without anything having turned over. A reset time that
    /// has moved forward is the provider saying so; a fraction that has
    /// dropped forty points has not slid, it has turned over.
    ///
    /// **Never for a balance or a top-up pack.** `Kind.balance` is prepaid
    /// credit and not a limit: there is no window to turn over, `resetsAt` is
    /// always nil, and on DeepSeek the fraction is a *setting* — so the test
    /// would fire when somebody moved a picker. `Kind.topUp` is the same
    /// shape bought in tokens: buying a second pack drops the fraction by
    /// forty points without any window having reset, and announcing that as a
    /// reset is a notification about something that did not happen.
    ///
    /// **Credits turn over only when the provider says so.** Qoder's allowance
    /// is the plan *plus* any pack bought on top, so buying one raises the
    /// limit and drops the fraction forty points with nothing reset — the
    /// top-up case again, inside a figure that does also reset. A fall is
    /// therefore not evidence for `.credits`, `.sharedCredits` or the parts of
    /// Qoder's total; only a reset time that moved forward is.
    func hasTurnedOver(since fraction: Double, resetsAt previous: Date?) -> Bool {
        guard kind != .balance, kind != .topUp else { return false }
        // A minute of slack: a reset time is often rounded, and a second of
        // jitter is not a new window.
        let movedOn = resetsAt.map { new in
            previous.map { new.timeIntervalSince($0) > 60 } ?? false
        } ?? false
        switch kind {
        case .credits, .sharedCredits, .planCredits, .dedicatedCredits, .rewardCredits: return movedOn
        default: break
        }
        return movedOn || fraction - usedFraction >= 0.4
    }
}

struct UsageWindow: Identifiable, Equatable, Codable, Sendable {
    /// What kind of window this is, kept as meaning rather than as text.
    ///
    /// Names are built on demand in `name` instead of being stored: a window
    /// is read once when the provider reports it but may be displayed long
    /// after, and storing the translation would freeze it in whichever
    /// language was current at the moment it was fetched.
    enum Kind: Equatable, Codable, Sendable {
        case fiveHour
        case weekly
        case spend
        /// Prepaid credit, which is **not a limit**. DeepSeek sells money
        /// rather than an allowance: there is no ceiling to reach, no window
        /// to turn over, and calling it a spend limit put the word "limit"
        /// on a row where none exists.
        case balance
        /// Devin's, which resets on a fixed daily boundary. The shortest
        /// window anyone else reports is five hours and the next is a week,
        /// so this had nowhere to map either.
        case daily
        /// An allowance counted in messages rather than in time. Devin's free
        /// plan reports one — so many messages, so many left — with no window,
        /// no reset and no length, which is why it is its own kind rather than
        /// a period nobody stated.
        case messages
        /// OpenCode Go's billing period. The others' longest window is a
        /// week, so this one had nowhere to map.
        case monthly
        /// An allowance bought on top of a window's, which is spent only once
        /// that window's is gone and which **never expires**. V2EX's
        /// `extra_usage` is the first: a pack of tokens with a stated size and
        /// a stated amount used, no reset, no length, and no clock.
        ///
        /// Its own kind rather than `.balance`, which is money, and rather
        /// than `.messages`, which is Devin's count of messages — the name
        /// would be wrong on the card either way. And **not** a window: a pack
        /// that is topped up has not turned over, which is why
        /// `hasTurnedOver` excludes it alongside `.balance`.
        case topUp
        /// An allowance counted in the provider's own credits, with a reset it
        /// states and no length it claims. Qoder's is the first: the plan's
        /// credits and any pack bought on top, as one figure. Not `.monthly`,
        /// because a trial's run a fortnight and nothing in the reply says how
        /// long a period is — a name that states a length would be a claim.
        case credits
        /// A team's pool of those credits, shared by everyone on the plan and
        /// reported beside the member's own. Its own kind so the two rows are
        /// told apart on the card, and so they are never summed into one.
        case sharedCredits
        /// Two of the three parts Qoder's `total_quota` adds up, drawn on
        /// their own when the reader asks for them: the plan's own credits,
        /// and the credits tied to one model family. The third, a resource
        /// pack bought on top, is a `.topUp`. Each is spent and lapses on its
        /// own, so the sum can read as plenty while one of them is nearly
        /// gone. Not `.credits`, which is the total they would share a name
        /// with on the card.
        case planCredits
        case dedicatedCredits
        /// The part of a credit allowance a platform gave away rather than
        /// sold — WorkBuddy's 平台奖励积分 — reported beside the total it is
        /// already inside. Granted piecemeal and **lapsing grant by grant**
        /// rather than resetting, so it carries an expiry (`nextExpiry`) and
        /// no reset. Its own kind so the card never reads it as a second
        /// allowance to add to the first.
        case rewardCredits
        case other(seconds: Int)
    }

    /// Stable across refreshes, so SwiftUI keeps a row's identity while its
    /// numbers change.
    let id: String
    /// Provider-reported grant identity, separate from the stable row and any reset date.
    var cycleID: String?
    let kind: Kind
    /// The model this limit is scoped to, when the provider scopes it to one.
    /// A product name, so it is never translated.
    let scope: String?
    /// 0...1 under normal conditions, but a provider may report over 100%
    /// once a limit is exceeded.
    let usedFraction: Double
    let windowSeconds: Int
    let resetsAt: Date?

    /// Whether `windowSeconds` is a length the provider actually **stated**,
    /// or one chosen so the row sorts.
    ///
    /// They are not the same thing and only one of them can be divided by.
    /// Kimi's weekly allowance reports a reset and no length — the window
    /// rolls, so the reset lands anywhere inside the week — and its seconds
    /// exist to put it after the shorter windows; Cursor's pools reset with a
    /// billing cycle that is 28 to 31 days and are stored as a flat 30. Both
    /// are fine to sort by and fine to leave undisplayed, and both would make
    /// `elapsedFraction` draw an arc nobody reported.
    var reportsLength: Bool = true

    /// Where this limit's denominator came from, when it did not come from the
    /// provider.
    ///
    /// Set only where a provider states how much of an allowance is **left**
    /// and never how large the allowance is. The row says which on screen and
    /// in `--json`, because the rule everywhere else is that a percentage comes
    /// from the provider.
    ///
    /// **This is why it is not `scope`.** Scope is a product name and
    /// `Docs/json-output.md` promises it reads the same in every language — a
    /// translated qualifier there breaks any script matching on it, which is
    /// exactly what putting "since top-up" in it did. A case here has a stable
    /// token for the contract and a localized title for the card.
    enum Estimate: String, Equatable, Codable, Sendable {
        /// Command Code: the monthly grant, from its published plan price.
        case planPrice
        /// DeepSeek: the highest balance Pulse has watched.
        case sinceTopUp
        /// DeepSeek: a figure the reader typed.
        case yourBudget

        var title: String {
            switch self {
            case .planPrice: .localized("estimated")
            case .sinceTopUp: .localized("since top-up")
            case .yourBudget: .localized("of your budget")
            }
        }
    }

    struct BalanceDenominator: Equatable, Codable, Sendable {
        let amount: Double
        let currency: String
    }

    var balanceDenominator: BalanceDenominator?
    var estimate: Estimate?

    /// The soonest a part of this allowance **stops existing**, as the
    /// provider states it: how much, and when.
    ///
    /// Not a reset. A reset gives the allowance back; this takes it away —
    /// Qoder's bonus packs each carry their own `expires_at`, and a total of
    /// 586 can hold 500 that are gone by the end of the month. The card shows
    /// whichever of this and `resetsAt` comes first. Nil where the provider
    /// states no expiry, which is everywhere but Qoder.
    struct Expiry: Equatable, Codable, Sendable {
        /// In the allowance's own unit — Qoder's or StepFun's credits.
        let amount: Double
        let at: Date
        /// Whether `amount` is all the row has left, so the card says those
        /// credits expire rather than "of which" — a Qoder part whose one pack
        /// is the whole of it (issue #76). Nil where nobody said: the reading
        /// is "of which", which is never wrong about the total.
        var coversRemainder: Bool? = nil
        /// When the credits lapse on more than one day: how many days, and
        /// how much in all. Qoder's daily sign-in grant expires thirty days
        /// after each claim, so a pack row can hold a lot a day for a month,
        /// and naming only the soonest said 100 of 400 had a deadline when all
        /// of them did (issue #76). Nil for a single day. `amount` and `at`
        /// stay the soonest lot's, which is what `--json` reports.
        var lots: Int? = nil
        var totalAmount: Double? = nil

        /// The soonest parts to lapse: everything ending on the same day as
        /// the first one to, added up. Six packs a day apart are six dates;
        /// two an hour apart are one, and "86 expire" beside another 100 going
        /// that same evening would understate the day. Only parts still ahead
        /// of `now` with something left in them count; nil when there are
        /// none.
        static func soonest(of parts: [(amount: Double, at: Date)], after now: Date,
                            calendar: Calendar = .current) -> Expiry? {
            let ahead = parts.filter { $0.at > now && $0.amount > 0 }
            guard let first = ahead.map(\.at).min() else { return nil }
            let sameDay = ahead.filter { calendar.isDate($0.at, inSameDayAs: first) }
            var expiry = Expiry(amount: sameDay.reduce(0) { $0 + $1.amount }, at: first)
            let days = Set(ahead.map { calendar.startOfDay(for: $0.at) })
            if days.count > 1 {
                expiry.lots = days.count
                expiry.totalAmount = ahead.reduce(0) { $0 + $1.amount }
            }
            return expiry
        }
    }

    var nextExpiry: Expiry?

    /// The allowance in its own unit, as the provider states it, where it
    /// states one: Qoder's credits (issue #88). Two parts at the same
    /// percentage can be 6,000 credits and 2,700, and only these say which.
    /// Drawn on the detailed card behind a setting; never the ring, and never
    /// a percentage of its own — `usedFraction` stays the one the row shows.
    struct Amounts: Equatable, Codable, Sendable {
        let used: Double
        /// Only as stated: an unstated remainder is not worked out from the
        /// other two, so a row counted as "left" then shows no amount.
        let remaining: Double?
        let limit: Double
        /// The currency these amounts are written in, where the provider
        /// states money rather than a count of its own credits. Nil for the
        /// credit amounts that existed before this field.
        var currency: String? = nil
    }

    var amounts: Amounts?

    /// A name the reporter gave this limit, used in place of the one built
    /// from `kind`.
    ///
    /// **Extensions only.** A built-in provider's limits are named by Pulse,
    /// in the reader's language; an extension's are named by the program,
    /// which knows what they are and Pulse does not. Never translated.
    var label: String?

    /// Spelled out because the hand-written `init(from:)` below suppresses the
    /// synthesised one. Same order and same defaults as before.
    init(
        id: String,
        kind: Kind,
        scope: String?,
        usedFraction: Double,
        windowSeconds: Int,
        resetsAt: Date?,
        reportsLength: Bool = true,
        estimate: Estimate? = nil,
        isExhausted: Bool = false,
        reportsExhaustion: Bool = false,
        nextExpiry: Expiry? = nil,
        amounts: Amounts? = nil,
        label: String? = nil,
        cycleID: String? = nil
    ) {
        self.id = id
        self.cycleID = cycleID
        self.kind = kind
        self.scope = scope
        self.usedFraction = usedFraction
        self.windowSeconds = windowSeconds
        self.resetsAt = resetsAt
        self.reportsLength = reportsLength
        self.estimate = estimate
        self.isExhausted = isExhausted
        self.reportsExhaustion = reportsExhaustion
        self.nextExpiry = nextExpiry
        self.amounts = amounts
        self.label = label
    }

    /// Decoded by hand for one reason: `estimate` replaced a stored
    /// `isEstimated: Bool`, and a cache written by 1.0.9 carries the old key.
    /// The synthesised decoder ignores it and leaves `estimate` nil, so the
    /// first launch after upgrading drew Command Code's inferred monthly
    /// percentage with nothing marking it as inferred — until that provider
    /// happened to refresh, which on the ceiling is half an hour, and never at
    /// all for `--json` if the app is not running.
    ///
    /// `.planPrice` because it was the only estimate that existed when that
    /// key was being written.
    init(from decoder: any Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        id = try container.decode(String.self, forKey: .id)
        cycleID = try container.decodeIfPresent(String.self, forKey: .cycleID)
        kind = try container.decode(Kind.self, forKey: .kind)
        scope = try container.decodeIfPresent(String.self, forKey: .scope)
        usedFraction = try container.decode(Double.self, forKey: .usedFraction)
        windowSeconds = try container.decode(Int.self, forKey: .windowSeconds)
        resetsAt = try container.decodeIfPresent(Date.self, forKey: .resetsAt)
        reportsLength = try container.decodeIfPresent(Bool.self, forKey: .reportsLength) ?? true
        isExhausted = try container.decodeIfPresent(Bool.self, forKey: .isExhausted) ?? false
        reportsExhaustion = try container.decodeIfPresent(Bool.self, forKey: .reportsExhaustion) ?? false
        nextExpiry = try container.decodeIfPresent(Expiry.self, forKey: .nextExpiry)
        amounts = try container.decodeIfPresent(Amounts.self, forKey: .amounts)
        balanceDenominator = try container.decodeIfPresent(BalanceDenominator.self, forKey: .balanceDenominator)
        label = try container.decodeIfPresent(String.self, forKey: .label)

        if let estimate = try container.decodeIfPresent(Estimate.self, forKey: .estimate) {
            self.estimate = estimate
        } else {
            let legacy = try container.decodeIfPresent(Bool.self, forKey: .isEstimated) ?? false
            self.estimate = legacy ? .planPrice : nil
        }
    }

    /// Written by hand alongside the decoder, because `CodingKeys` carries a
    /// legacy case with no property behind it. **`isEstimated` is read and
    /// never written**: nothing new should be putting the old shape back on
    /// disk.
    func encode(to encoder: any Encoder) throws {
        var container = encoder.container(keyedBy: CodingKeys.self)
        try container.encode(id, forKey: .id)
        try container.encodeIfPresent(cycleID, forKey: .cycleID)
        try container.encode(kind, forKey: .kind)
        try container.encodeIfPresent(scope, forKey: .scope)
        try container.encode(usedFraction, forKey: .usedFraction)
        try container.encode(windowSeconds, forKey: .windowSeconds)
        try container.encodeIfPresent(resetsAt, forKey: .resetsAt)
        try container.encode(reportsLength, forKey: .reportsLength)
        try container.encodeIfPresent(balanceDenominator, forKey: .balanceDenominator)
        try container.encodeIfPresent(estimate, forKey: .estimate)
        try container.encode(isExhausted, forKey: .isExhausted)
        if reportsExhaustion { try container.encode(true, forKey: .reportsExhaustion) }
        try container.encodeIfPresent(nextExpiry, forKey: .nextExpiry)
        try container.encodeIfPresent(amounts, forKey: .amounts)
        try container.encodeIfPresent(label, forKey: .label)
    }

    private enum CodingKeys: String, CodingKey {
        case balanceDenominator
        case id, cycleID, kind, scope, usedFraction, windowSeconds, resetsAt
        case reportsLength, isExhausted, reportsExhaustion, estimate, nextExpiry, amounts, label
        /// Written by 1.0.9 and earlier. Read, never written.
        case isEstimated
    }

    /// Whether the denominator was inferred at all, which is what `--json`
    /// reports and what anything holding Pulse to "figures the provider
    /// reported" filters on.
    var isEstimated: Bool { estimate != nil }

    /// Whether the provider says this limit is spent.
    ///
    /// Taken from the provider rather than inferred, because they are the ones
    /// who decide: Claude Code reports a `severity` and a `locked_reason` per
    /// limit, Codex a `limit_reached` per group. A percentage can also sail
    /// past 100 on a spend limit, at which point the ring is already full and
    /// only this can say so.
    var isExhausted: Bool = false

    /// Whether `isExhausted` is the provider's verdict **both ways**: false
    /// then means "still usable", even at 100%.
    ///
    /// Most readers only ever set `isExhausted` to true, so false means "said
    /// nothing" and a figure at 100% has always read as spent. Some providers
    /// say otherwise: TrustedRouter's alert-only budget stops nothing,
    /// Helmcode's bought packs carry on past the plan, and WorkBuddy's reward
    /// credits are a part of an allowance that may still have room. Only a
    /// reader that knows sets this; the default keeps 100% meaning spent.
    var reportsExhaustion: Bool = false

    /// Whether a figure at 100% may be read as spent when the provider has
    /// not said so. Not for a reader that gives its own verdict
    /// (`reportsExhaustion`), and not for money (`.balance`, `.topUp`): their
    /// denominator is Pulse's observation, the reader's own figure or a pack
    /// that moves when one is bought, and only the provider's flag may call
    /// them spent.
    var fullMeansSpent: Bool {
        !reportsExhaustion && kind != .balance && kind != .topUp
    }

    /// Spent, as the ring, the card, the menu and the notifications read it:
    /// the provider's word, or 100% where `fullMeansSpent` allows it. The
    /// figure itself is never changed — a usable limit at 100% still shows
    /// 100%, in the warning colour rather than the spent one.
    var isSpent: Bool {
        isExhausted || (fullMeansSpent && usedFraction >= 1)
    }

    /// How much of this window has gone by, 0...1 — the other half of the
    /// reading the rail can show.
    ///
    /// "80% used" says nothing on its own about whether that is a problem: 80%
    /// spent a fifth of the way into the window means running out, and 80%
    /// spent with minutes left on the clock means it was budgeted about right.
    /// The two are only comparable when both are on screen.
    ///
    /// **Nil rather than a guess.** It needs a reset time *and* a length, and
    /// a provider that reports one without the other cannot have this worked
    /// out for it — the same rule that drops a window whose length can't be
    /// read rather than inventing one.
    func elapsedFraction(at now: Date = Date()) -> Double? {
        // `windowSeconds > 0` is not evidence that a length was reported — a
        // sort key is also a positive number. Dividing by one draws a fraction
        // the provider never gave, which is the one thing this app does not do
        // outside the labelled money estimate.
        guard reportsLength, let resetsAt, windowSeconds > 0 else { return nil }
        let remaining = resetsAt.timeIntervalSince(now)
        return min(max(1 - remaining / Double(windowSeconds), 0), 1)
    }

    /// The fraction the outer window-clock arc should draw in the selected
    /// direction. The evidence requirement stays in `elapsedFraction`: both
    /// directions are nil unless the provider stated a reset and a duration.
    func windowClockFraction(
        direction: WindowClockDirection,
        at now: Date = Date()
    ) -> Double? {
        guard let elapsed = elapsedFraction(at: now) else { return nil }
        return direction == .remaining ? 1 - elapsed : elapsed
    }

    var name: String {
        if let label { return label }
        let base: String = switch kind {
        case .fiveHour: .localized("5-hour limit")
        case .weekly: .localized("Weekly limit")
        case .spend: .localized("Spend limit")
        case .balance: .localized("Balance")
        case .daily: .localized("Daily limit")
        case .messages: .localized("Message allowance")
        case .monthly: .localized("Monthly limit")
        case .topUp: .localized("Top-up pack")
        // Not "Credits", which is already the About pane's acknowledgements
        // and translates as 致谢 — one key cannot be both.
        case .credits: .localized("Credit allowance")
        case .sharedCredits: .localized("Team credits")
        case .planCredits: .localized("Plan credits")
        case .dedicatedCredits: .localized("Dedicated credits")
        case .rewardCredits: .localized("Reward credits")
        // Days only when it is a whole number of them: rounded, 36 hours read
        // as a two-day limit. Never below an hour, which is the finest unit
        // anything here states.
        case .other(let seconds):
            seconds >= 86_400 && seconds % 86_400 == 0
                ? .localized("\("\(seconds / 86_400)")-day limit")
                : .localized("\("\(max(Int((Double(seconds) / 3_600).rounded()), 1))")-hour limit")
        }
        let scoped = scope.map { "\(base) · \($0)" } ?? base
        return estimate.map { "\(scoped) · \($0.title)" } ?? scoped
    }

    /// Rounded to the nearest whole number, **except that anything used at
    /// all never reads as 0%**.
    ///
    /// The mark says so whether the figure does or not: the ring's arc is
    /// drawn with a round cap and the progress bar with a capsule, so the
    /// smallest non-zero reading still puts a dot of colour on screen. A
    /// figure of 0% beside it is the same number disagreeing with itself, and
    /// the colour is the half that is right — you have started. It is also
    /// what the providers do: Cursor reports 0.03% and its own page says 1%.
    var percentText: String { percentText(remaining: false) }

    /// The same figure as `percentText`, as a number.
    ///
    /// One rule, two renderings: `--json` prints an integer and the panel
    /// prints a string, and a status line built from the first must agree with
    /// the ring built from the second. Two copies of "never round away the
    /// fact that there is *some*" would eventually disagree by a point, at the
    /// one end where a point is the whole message.
    func percentValue(remaining: Bool = false) -> Int {
        Self.figure(remaining ? remainingFraction : usedFraction)
    }

    /// Formats a raw `usedFraction` with the same endpoint-preserving rounding
    /// as `percentText(remaining:)`, so historical samples match live bars.
    static func percentValue(usedFraction: Double, remaining: Bool = false) -> Int {
        guard usedFraction.isFinite else { return 0 }
        let target = remaining ? min(max(1 - usedFraction, 0), 1) : usedFraction
        return figure(target)
    }

    static func percentText(usedFraction: Double, remaining: Bool = false) -> String {
        "\(percentValue(usedFraction: usedFraction, remaining: remaining))%"
    }

    /// The same reading counted from the other end, when the user has asked to
    /// see what is **left**.
    ///
    /// **Both ends get the rule, not just one.** Subtracting the figure above
    /// from 100 looks tidier and is wrong at the extremes: a window 99.6%
    /// spent would read "0% left" while there is still something there, which
    /// is the same lie the rule above exists to prevent, told backwards. And a
    /// window 0.4% spent would read "100% left" when it isn't.
    ///
    /// So the figure shown is the one being displayed, held off both ends:
    /// nothing left reads 0%, anything left reads at least 1%, and nothing
    /// used reads 100% while anything used reads at most 99%. The two views
    /// need not sum to 100 — only one of them is ever on screen.
    func percentText(remaining: Bool) -> String {
        "\(percentValue(remaining: remaining))%"
    }

    /// A fraction as a whole percentage that never rounds away the fact that
    /// there is *some*, or that there is *not all*.
    private static func figure(_ fraction: Double) -> Int {
        // **NaN first, because `min`/`max` propagate it rather than clamping**
        // and `Int(NaN)` traps. A budget of "inf" typed into Settings reached
        // here as (inf − balance)/inf, and the panel then crashed on every
        // launch until the field was cleared, because the figure is persisted.
        // Guarded at the source too; this is the one that cannot be bypassed.
        guard fraction.isFinite else { return 0 }
        let percent = min(max(fraction, 0), 1) * 100
        if percent <= 0 { return 0 }
        if percent >= 100 { return 100 }
        return Int(min(max(percent.rounded(), 1), 99))
    }

    /// What is left of the window, 0...1 — the arc when the figure is flipped.
    var remainingFraction: Double { min(max(1 - usedFraction, 0), 1) }

    /// "5h" / "7d" style description of the window's length.
    ///
    /// The counts are interpolated as strings: an `Int` in a localization key
    /// produces `%lld`, which won't match a `%@` entry in the strings file and
    /// falls through to English without complaining.
    var lengthText: String {
        let hours = Double(windowSeconds) / 3600
        if hours >= 24 {
            return String.localized("\("\(Int((hours / 24).rounded()))") days")
        }
        return String.localized("\("\(Int(hours.rounded()))") hours")
    }
}

/// The account and organization a route's figures belong to, as far as the
/// route could establish them.
///
/// **Identity is not one field, and a user id is not an organization.** Devin's
/// endpoint is scoped to an organization, while the plan row its app saves is
/// keyed only by a user id — so two readings sharing a user id can still be two
/// different organizations' allowances, and treating the user id as the whole
/// answer mixes them. This carries route and organization beside the identity
/// so a match has to agree on all three.
struct UsageScope: Equatable, Codable, Sendable {
    let route: UsageRoute
    /// The organization the route was scoped to, when it named one. Nil for a
    /// saved row, which names no organization at all.
    let organization: String?
    /// The account the route could name: a browser session's user id, the
    /// account id in a saved row's key, or — for a pasted credential, which
    /// names nobody — a hash of the credential, never the credential itself.
    /// Nil is never a match.
    let identity: String?

    /// Whether one reading's figures describe the same account's same
    /// allowance as another's.
    ///
    /// Every part has to agree, and an identity missing on either side is not
    /// a wildcard — it is the absence of evidence, which is not a match.
    static func match(_ a: UsageScope?, _ b: UsageScope?) -> Bool {
        guard let a, let b, a.route == b.route, a.organization == b.organization,
               let aIdentity = a.identity, let bIdentity = b.identity,
               !aIdentity.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
               !bIdentity.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        else { return false }
        if a.route == .endpoint {
            guard let organization = a.organization, !organization.isEmpty else { return false }
        }
        return aIdentity == bIdentity
    }
}

/// Everything Pulse currently knows about one provider.
struct ProviderUsage: Identifiable, Equatable, Sendable {
    /// Why there is nothing to show.
    ///
    /// Kept as a case rather than a finished sentence for the same reason
    /// `UsageWindow.Kind` is: the text is produced when it's displayed, so it
    /// follows the language setting instead of freezing at whichever language
    /// was current when the reading was taken.
    enum Unavailability: String, Equatable, Sendable {
        case loading
        /// Claude Code's status line hook hasn't been registered.
        case notConnected
        /// Registered, but Claude Code hasn't reported anything yet.
        case awaitingResponse
        case noLimitsReported
        case signInRequired
        /// No usable Claude Code login, and nothing captured either.
        case claudeSignInRequired
        /// Signed in, but the login Claude Code saved has gone stale and
        /// nothing here can renew it.
        case claudeLoginExpired
        /// The desktop route, and its three separate ways of coming up empty.
        /// No desktop app on this Mac, or one that has never been signed in.
        case claudeDesktopNotSignedIn
        /// Its cookie store is there and its keychain key was not handed over
        /// — the prompt was denied, or dismissed. The remedy is to ask again,
        /// which is what the pane's own refresh does.
        case claudeDesktopKeyRefused
        /// The session was read and the service refused it.
        case claudeDesktopSessionExpired
        /// The `codex` command isn't installed, or isn't where we looked.
        case codexNotInstalled
        /// Found `codex`, but `codex app-server` wouldn't start.
        case codexServerFailed
        /// Kiro CLI is absent, too old for the native usage method, or signed out.
        case kiroNotInstalled
        case kiroVersionUnsupported
        case kiroSignInRequired
        /// Antigravity's limits live in a server it only runs while it is open.
        case antigravityNotRunning
        /// It **is** open, and every helper it runs refused this RPC — a
        /// version bump, or the app still starting. Its own case because
        /// "Open Antigravity" is false advice when it is already open, and
        /// because a fault the user can only wait out is not one to be told
        /// about on a timer.
        case antigravityNotAnswering
        /// Cursor has never been signed in on this Mac, so there is no login
        /// to borrow.
        case cursorSignInRequired
        /// There is a login, and the account refused it.
        case cursorLoginExpired
        /// The editor sealed its token and the keychain did not hand the key
        /// over — denied, dismissed, or not yet asked. Opening Cursor will
        /// not help; Refresh asks again.
        case cursorKeyRefused
        /// Grok Build's CLI has never signed in on this Mac, so there is no
        /// login to borrow. Its own case rather than `.signInRequired`, which
        /// names Codex — the trap the rest of this enum was fixed for once
        /// already.
        case grokSignInRequired
        /// There is a login and it has aged out. The CLI renews its own token
        /// while it is used and nothing renews it for Pulse, so the remedy is
        /// to use Grok, exactly as with Cursor.
        case grokLoginExpired
        /// A plan that simply does not include Grok Bot. Not a failure to
        /// report anything — a complete answer, and "no limits reported"
        /// would send someone looking for a fault that is not there.
        case grokBotNotIncluded
        /// An account Pulse signed in to itself, whose login has gone and
        /// cannot be renewed. Names no provider: every added account can
        /// reach this, and a message naming one is the trap the rest of this
        /// enum was fixed for once already.
        case signedOut
        /// Never signed in here, as against a login that has since gone bad.
        /// The difference is one word, and it is the difference between an
        /// instruction and a puzzle.
        case notSignedIn
        /// Ollama has no quota API: the figures come from its signed-in
        /// settings page, so what it needs is a browser session rather than a
        /// key, and the three ways that can fail are worth telling apart.
        case ollamaSessionMissing
        case ollamaSessionExpired
        /// The page was fetched and did not contain the two figures. Reported
        /// rather than shown as zero: reading a page is reading someone's
        /// layout, and a layout can change.
        case ollamaPageChanged
        /// Volcengine's CLI isn't on this Mac. Named rather than shared,
        /// because the remedy is a specific command and the alternative — an
        /// access key pair — is a different thing to be told about.
        case volcengineCLIMissing
        /// Antigravity's `agy` CLI is not on this Mac, with *CLI* chosen as
        /// the route. Automatically its absence is no reason at all: the
        /// language server's stands (`AntigravityUsageService.weigh`).
        case antigravityCLIMissing
        /// `agy` is older than 1.1.11, where `/usage` would be sent to the
        /// model as a prompt, so it is not asked (`cliMinimumVersion`).
        case antigravityCLIOutdated
        /// It is installed and has never been signed in, or the session went.
        case volcengineSignInRequired
        /// The key works and the account has no Coding Plan running on it.
        ///
        /// Measured with a live Coding Plan key whose subscription had lapsed:
        /// `500 当前用户不存在coding plan`, over an HTTP 200, on all three
        /// hosts, from a key that answers a `glm-4-flash` completion perfectly
        /// well. The plan is a **subscription on the account**, not a property
        /// of the key, so authentication succeeding says nothing about whether
        /// there is a quota to report. A complete answer, not a fault — and it
        /// used to be reported as "the service returned an error", which sends
        /// somebody to look for an outage instead of at their subscription.
        case zaiNoCodingPlan
        /// Devin's figures come out of the cache its own app keeps, so an
        /// app that has never run here has nothing to read. Its own case
        /// because the remedy is to install or open something, not to sign in
        /// to anything.
        case devinAppMissing
        /// The app has run here and its store holds no plan — never signed in,
        /// or a build that stopped writing the row.
        case devinPlanUnread
        /// A token was pasted with no organisation beside it. The quota path
        /// is scoped by one and nothing on this Mac carries it, so this is a
        /// separate answer from a missing token: half of what is needed is
        /// there, and saying "add a key" about a field that has one is the
        /// kind of message that sends people to re-paste what already works.
        case devinOrganizationMissing
        /// Xiaomi's console answers only to a browser session; the same
        /// three ways it can fail as Ollama's, named separately because the
        /// remedy names a different site.
        case xiaomiSessionMissing
        case xiaomiSessionExpired
        /// The session works and the account has no Coding Plan on it — it
        /// buys tokens by the yuan instead. A complete answer, not a fault,
        /// and the same distinction `zaiNoCodingPlan` exists for.
        case xiaomiNoCodingPlan
        /// Qoder's account page answers only to a browser session; missing
        /// and expired are the two ways that fails, named for the site the
        /// remedy sends somebody to.
        case qoderSessionMissing
        case qoderSessionExpired
        /// The session works and the account reports a credit limit of zero.
        /// A complete answer — nothing has been granted — and not a ring at
        /// 100%, which would say something was spent.
        case qoderNoCredits
        /// StepFun's console answers only to a browser session, and a working
        /// one can find no Step Plan on the account — an answer, like Xiaomi's.
        case stepFunSessionMissing
        case stepFunSessionExpired
        case stepFunNoPlan
        /// A provider whose address is the reader's own has not been given
        /// one. Separate from a missing key because they are two fields and
        /// two steps, and "add an API key" about the one that already has a
        /// key sends people to re-paste what already works.
        ///
        /// **Names no provider**, so a second self-hosted service can share
        /// it — the rule the rest of this enum was fixed for once already.
        case serverAddressMissing
        /// There is an address and Pulse will not send a key to it: not a URL,
        /// or plain http to a host out on the internet. Refused rather than
        /// quietly rewritten, because an address silently changed is a
        /// credential going somewhere nobody looked.
        case serverAddressRefused
        /// No key has been entered for a provider that needs one.
        case apiKeyMissing
        /// There is a key, and the service refused it.
        case apiKeyRefused
        case unreachable
        /// "System Proxy Only" is on and macOS has no proxy switched on, so
        /// the request was never sent (`NetworkSession.refuses`).
        case systemProxyOff
        case unreadableReply
        case rateLimited
        case serverError
        /// An extension's folder is still listed but its program is not there,
        /// or can no longer be run.
        case extensionMissing
        /// An extension's program ran past its time limit and was stopped.
        case extensionTimedOut
        /// An extension's program finished with an error, or printed nothing.
        case extensionFailed
        /// An extension says its own login has expired. Its own, not one Pulse
        /// holds, so the remedy is wherever that program keeps it.
        case extensionSignedOut
        // Shared by every profiled provider, so none of them may name one.
        /// No browser session has been read for it yet.
        case sessionMissing
        /// The session that was read has been refused.
        case sessionExpired
        /// It reads a login its own app or CLI saves, and there isn't one.
        case localLoginMissing
        /// That login is there and has been refused.
        case localLoginExpired
        /// It reads what its own app keeps on this Mac, and nothing is there.
        case localAppMissing
        /// It asks its own app while the app runs, the app is not running,
        /// and no browser session has been read to ask without it. Not
        /// missing setup: a banked reading stands in until the app is back.
        case localAppClosed
        /// The route is pinned to its own app, and the app is not running.
        /// A banked reading stands in, as for `localAppClosed`.
        case localAppNotRunning
        /// What its own app keeps on this Mac is there, but the app marked the
        /// figures unknown or failed instead of writing them. Not a quota
        /// without a size (`noLimitsReported`): nothing was stated at all.
        case localQuotaUnsaved
        /// The service answered: this account has no plan with limits. An
        /// answer, not an outage.
        case noPlan

        var message: String {
            switch self {
            case .loading: .localized("Loading…")
            case .notConnected: .localized("Connect Claude Code in Settings to see usage.")
            case .awaitingResponse: .localized("Waiting for the next Claude Code response.")
            case .noLimitsReported: .localized("No limits reported.")
            case .signInRequired: .localized("Sign in to Codex to see usage.")
            case .claudeSignInRequired: .localized("Sign in to Claude Code to see usage.")
            case .claudeLoginExpired: .localized("Claude Code's saved login expired. Use Claude Code, or connect the status line.")
            case .claudeDesktopNotSignedIn: .localized("Sign in to the Claude desktop app to see usage.")
            case .claudeDesktopKeyRefused: .localized("Pulse needs keychain access for the Claude desktop app's session. Refresh to ask again.")
            case .claudeDesktopSessionExpired: .localized("The Claude desktop app's session was refused. Open it and sign in again.")
            case .codexNotInstalled: .localized("Codex isn't installed.")
            case .codexServerFailed: .localized("Couldn't start the Codex helper.")
            case .kiroNotInstalled: .localized("Kiro CLI isn't installed.")
            case .kiroVersionUnsupported: .localized("Update Kiro CLI to read subscription usage.")
            case .kiroSignInRequired: .localized("Sign in to Kiro CLI to see usage.")
            case .antigravityNotRunning: .localized("Open Antigravity to see its usage.")
            case .antigravityNotAnswering: .localized("Antigravity is open but didn't answer. Restarting it usually helps.")
            case .cursorSignInRequired: .localized("Sign in to Grok Build to see usage.")
            case .cursorLoginExpired: .localized("Grok Build's saved login was refused. Open Grok Build to renew it.")
            case .cursorKeyRefused: .localized("Pulse needs keychain access for Grok Build's saved login. Refresh to ask again.")
            case .grokSignInRequired: .localized("Sign in to Grok to see usage.")
            case .grokLoginExpired: .localized("Grok's login expired. Use Grok to renew it.")
            case .grokBotNotIncluded: .localized("This Grok Build plan doesn't include Grok Bot.")
            case .signedOut: .localized("Sign in to this account again in Settings.")
            case .notSignedIn: .localized("Sign in from Settings to see usage.")
            case .xiaomiSessionMissing: .localized("Sign in to Xiaomi's platform in a browser to see usage.")
            case .xiaomiSessionExpired: .localized("Xiaomi's saved session expired. Sign in again in your browser.")
            case .xiaomiNoCodingPlan: .localized("No Coding Plan on this Xiaomi account.")
            case .qoderSessionMissing: .localized("Sign in to Qoder in a browser to see usage.")
            case .qoderSessionExpired: .localized("Qoder's saved session expired. Sign in again in your browser.")
            case .qoderNoCredits: .localized("This Qoder account has no credits.")
            case .stepFunSessionMissing: .localized("Sign in to StepFun's platform in a browser to see usage.")
            case .stepFunSessionExpired: .localized("StepFun's saved session expired. Sign in again in your browser.")
            case .stepFunNoPlan: .localized("No Step Plan on this StepFun account.")
            case .ollamaSessionMissing: .localized("Add an Ollama session in Settings.")
            case .ollamaSessionExpired: .localized("The Ollama session expired. Sign in again and add it.")
            case .ollamaPageChanged: .localized("Ollama's page has changed and can no longer be read.")
            case .volcengineCLIMissing: .localized("Install arkcli and run `arkcli auth login`, or add access keys in Settings.")
            case .antigravityCLIMissing: .localized("The agy CLI isn't installed. Install it, or choose another source in Settings.")
            case .antigravityCLIOutdated: .localized("This version of the agy CLI can't report usage. Update it to 1.1.11 or later.")
            case .volcengineSignInRequired: .localized("arkcli isn't signed in. Run `arkcli auth login`.")
            case .zaiNoCodingPlan: .localized("That key works. The account has no Coding Plan running on it.")
            case .devinAppMissing: .localized("Devin isn't installed.")
            case .devinPlanUnread: .localized("Open Devin and sign in, so it can record your plan.")
            case .devinOrganizationMissing: .localized("Add your Devin organization after the token, separated by a space.")
            case .serverAddressMissing: .localized("Add the server address in Settings.")
            case .serverAddressRefused: .localized("The address needs https://, unless the server is on your own network.")
            case .apiKeyMissing: .localized("Add an API key in Settings.")
            case .apiKeyRefused: .localized("That key was refused. Check it in Settings.")
            case .unreachable: .localized("The service didn't respond.")
            case .systemProxyOff: .localized("No proxy is switched on in macOS, so Pulse didn't connect.")
            case .unreadableReply: .localized("Couldn't read the reply.")
            case .rateLimited: .localized("Checking too often — easing off.")
            case .serverError: .localized("The service returned an error.")
            case .extensionMissing: .localized("This extension's program can't be run. Check its folder.")
            case .extensionTimedOut: .localized("The extension didn't answer in time.")
            case .extensionFailed: .localized("The extension stopped with an error.")
            case .extensionSignedOut: .localized("The extension says its login has expired.")
            case .sessionMissing: .localized("Read a browser session in Settings.")
            case .sessionExpired: .localized("The browser session expired. Sign in on the website, then read it again in Settings.")
            case .localLoginMissing: .localized("Sign in with this service's own app or command-line tool first.")
            case .localLoginExpired: .localized("The saved login has expired. Sign in again with the service's own app or tool.")
            case .localAppMissing: .localized("Nothing saved on this Mac yet. Open the service's app once, then retry.")
            case .localAppClosed: .localized("Open the service's app, or read a browser session in Settings.")
            case .localAppNotRunning: .localized("Open the service's app to see usage.")
            case .localQuotaUnsaved: .localized("The app didn't save a quota Pulse can read on this Mac.")
            case .noPlan: .localized("This account has no plan with usage limits.")
            }
        }
    }

    enum State: Equatable, Sendable {
        /// Fetched from the provider, and current.
        case live
        /// The last known reading, from when the provider last reported one.
        case stale
        /// Nothing to show, and why.
        case unavailable(Unavailability)
    }

    /// Which account this reading belongs to. The provider alone stopped
    /// being enough once one of them could be signed in to twice.
    let account: AccountKey
    /// Ordered as the provider reports them; the first one drives the ring.
    ///
    /// `var` because `current(at:)` drops the ones that have since reset.
    var windows: [UsageWindow]
    let observedAt: Date?
    let state: State
    /// Plan name, when the provider names one.
    let plan: String?
    /// Service units have no exchange rate or monetary warning threshold.
    /// Keep the exact values through cache restores and language changes.
    struct UnitBalance: Codable, Equatable, Sendable {
        let amount: Double
        let unit: String
        var reserved: Double?
    }

    let unitBalance: UnitBalance?
    private let balanceDescription: String?
    var creditBalance: String? {
        if let unitBalance, let format = provider.profile?.formatUnitBalance { return format(unitBalance) }
        return balanceDescription
    }

    init(account: AccountKey, windows: [UsageWindow], observedAt: Date?, state: State,
         plan: String?, creditBalance: String?, unitBalance: UnitBalance? = nil,
         creditRemaining: CreditAmount? = nil, balanceExhausted: Bool = false,
         metrics: [UsageMetric] = [], productShare: ProductShare? = nil, origin: UsageRoute? = nil) {
        self.account = account
        self.windows = windows
        self.observedAt = observedAt
        self.state = state
        self.plan = plan
        self.unitBalance = unitBalance
        self.balanceDescription = creditBalance
        self.creditRemaining = creditRemaining
        self.balanceExhausted = balanceExhausted
        self.metrics = metrics
        self.productShare = productShare
        self.origin = origin
    }

    /// The same figure as a number, where there is one to compare.
    ///
    /// **Separate from `creditBalance` on purpose.** That is a display string
    /// and is sometimes prose — Codex says "Unlimited" — so nothing may be
    /// decided from it. A low-balance warning has to compare money against
    /// money, and it must not compare ¥ against $, so the currency travels
    /// with the amount.
    var creditRemaining: CreditAmount?
    /// Input to BalanceRing on a fresh reply. Only the provider can say so.
    var balanceExhausted = false
    /// Figures that are not limits, as an extension stated them
    /// (`UsageMetric`). Empty for every built-in provider. Drawn on the card
    /// under the limits; never the ring, and never a reading on their own.
    var metrics: [UsageMetric] = []
    /// How the provider splits the week between its products, where it says
    /// (`ProductShare`; Claude Code only). Shown in Settings and, where its
    /// part is on, on the card; never on the rail.
    var productShare: ProductShare?

    /// What the servers said during the check that produced this reading,
    /// for the connection diagnostics (`ResponseLog`). Only on a raw reading
    /// fresh from a check; the table the panel draws from never keeps it.
    var responses: [ResponseLog.Entry] = []
    /// In memory until the store accepts the originating refresh and login.
    /// Never encoded in readings or sent back across the bridge.
    var pendingClaudeIdentity: ClaudeAccountIdentity.Fingerprint?
    /// Only populated for a read-only comparison, before display rounding.
    var comparisonCredits: Double?

    var origin: UsageRoute?
    /// The account *and organization* the figures belong to, where the route
    /// can name them.
    ///
    /// **Not the same as `account`.** `AccountKey` is Pulse's own rail slot —
    /// one per login Pulse watches — while this is what the provider itself
    /// said. Devin is the only provider that needs it: its two routes need not
    /// answer for the same person *or the same organization*, and matching on a
    /// user id alone was exactly the mistake this replaces. A route whose scope
    /// cannot be established never matches another's.
    var sourceScope: UsageScope?
    /// A stale status-line capture is not necessarily a cache replacement.
    var isCached = false
    /// Only the latest fetch carries attempts; the cache stores the origin alone.
    var attempts: [ConnectionDiagnostic.Attempt] = []

    /// Whether two readings of this account must agree on their source scope
    /// before one may stand in for the other.
    ///
    /// **Computed from the provider, never set at each return site.** A flag
    /// written by hand was the earlier mistake: an expired snapshot, a missing
    /// app, or a reading restored from disk does not go through the one return
    /// that would have set it, so Devin was silently treated as shareable on
    /// exactly the paths that mattered. Devin's two routes can name different
    /// accounts and different organizations; every other provider's cannot.
    ///
    /// The two gateways too: each reading is only as good as the server it was
    /// read from, and the reader can point the account at another one. Qoder
    /// likewise: its two sites are two accounts, and the site is a setting;
    /// and StepFun's and MiniMax's.
    var requiresScopeMatch: Bool {
        switch account.provider {
        case .devin, .sub2api, .newAPI, .qoder, .stepFun, .minimax: true
        default: account.provider.profile?.requiresScopeMatch ?? false
        }
    }

    /// Money the provider says is left, and what it is denominated in.
    struct CreditAmount: Equatable, Sendable, Codable {
        let amount: Double
        /// An ISO code, as the provider gave it.
        let currency: String

        /// Short enough to read inside a ring.
        ///
        /// The rail's label is budgeted for "100%" — 38pt — and money is not
        /// bounded by anything: a ¥5,000 balance formats as "¥5,000.00" at
        /// 64pt and a US reader looking at a CNY account gets "CN¥5,000.00" at
        /// 83pt. Both were being truncated, because `minimumScaleFactor` stops
        /// at 0.6 and those need 0.56 and 0.43.
        ///
        /// So the ring gets a glance and the card keeps the figure. Rounding
        /// for display is what `percentText` already does; the exact balance is
        /// a hover away and is also in Settings.
        ///
        /// `.narrow` is what turns "CN¥" back into "¥": the wide form
        /// disambiguates currencies that share a symbol, which is worth 45pt
        /// somewhere the currency is not already fixed by the account.
        func railText(locale: Locale = LocalizationSource.locale) -> String {
            let magnitude = abs(amount)
            let (value, suffix): (Double, String) = if magnitude >= 1_000_000 {
                (amount / 1_000_000, "M")
            } else if magnitude >= 1_000 {
                (amount / 1_000, "k")
            } else {
                (amount, "")
            }

            // Three digits and a decimal point is as wide as this may get, so
            // anything into the hundreds loses its fraction rather than its
            // legibility. Cents survive only below a hundred, where they are
            // the part somebody might actually be watching.
            let places = abs(value) >= 100 ? 0 : (suffix.isEmpty ? 2 : 1)

            // **Truncated, never rounded.** A balance shown as more than it is
            // is the wrong way to be wrong — and it also settles the rollover
            // for free: 999,999 becomes "¥999k" rather than the "¥1,000k" that
            // rounding to one place produced.
            let scale = pow(10, Double(places))
            let shown = (value * scale).rounded(.towardZero) / scale

            return symbol(locale) + shown.formatted(
                .number.precision(.fractionLength(0...places)).grouping(.never)
                    .locale(locale)
            ) + suffix
        }

        /// The currency's symbol as every other amount in Pulse writes it
        /// (`Money.symbol`), so the ring's short figure and the card's full
        /// one agree.
        private func symbol(_ locale: Locale) -> String {
            Money.symbol(currency, locale: locale)
        }
    }

    var provider: Provider { account.provider }
    var id: String { account.id }

    /// The window the rail's ring shows.
    ///
    /// By default the one closest to being used up, so the ring reflects
    /// whichever limit will actually bite first. A provider can be pinned to a
    /// particular window in settings; a pin that no longer matches anything —
    /// a model that stopped being reported, say — quietly reverts to the
    /// default rather than leaving the ring blank.
    /// Whether this reading actually says anything.
    ///
    /// **Not `!windows.isEmpty`.** That was the test everywhere, on the fair
    /// assumption that a reading with no limits in it is a fetch that went
    /// wrong — every service that has nothing to report says
    /// `.noLimitsReported` rather than returning an empty `.live`. DeepSeek
    /// broke the assumption: it sells prepaid credit and reports no allowance,
    /// so on "balance only" a **complete** answer is deliberately a balance and
    /// no windows at all. Read as a failure, the cache kept handing back the
    /// previous reading and the setting appeared to do nothing.
    private var hasBalance: Bool {
        balanceDescription != nil || (unitBalance != nil && provider.profile?.formatUnitBalance != nil)
    }
    var reportsSomething: Bool { !windows.isEmpty || hasBalance }

    /// The reading as it stands at `now`: windows whose reset has passed are
    /// gone, and a reading whose figures are older than the cache keeps is
    /// gone entirely. Nil means nothing current survives.
    ///
    /// **Shared by the cache's write path and its read path.** The read path
    /// has always filtered a restored reading this way; the write path did
    /// not, so a service whose figures are a snapshot rather than a request —
    /// Devin's come out of a row its own app writes at launch — could hand
    /// the cache a live reading whose windows had already reset and whose
    /// stamp was a day old, and it went straight to the rail. The same rule
    /// now applies before those figures are ever banked or drawn.
    func current(at now: Date) -> ProviderUsage? {
        if let observedAt, now.timeIntervalSince(observedAt) > UsageCache.maximumAge { return nil }

        let kept = windows.filter { window in
            guard (window.resetsAt ?? .distantFuture) > now else { return false }
            if account.provider.profile?.expiresWholeBuckets == true, let expiry = window.nextExpiry,
               expiry.coversRemainder == true, expiry.lots == nil {
                return expiry.at > now
            }
            return true
        }
        guard !kept.isEmpty || hasBalance else { return nil }
        guard kept.count != windows.count else { return self }

        var copy = self
        copy.windows = kept
        // The product split describes the week of the account-wide weekly
        // limit. Dropping that week while keeping its split let Settings show
        // last week's shares beside this week, since the reset that hides
        // them (`AccountLiveUsageGroup.visibleShare`) went with the row.
        let isWeek = { (window: UsageWindow) in window.kind == .weekly && window.scope == nil }
        if windows.contains(where: isWeek), !kept.contains(where: isWeek) { copy.productShare = nil }
        return copy
    }

    func headlineWindow(preferring id: String? = nil) -> UsageWindow? {
        if let id, let pinned = windows.first(where: { $0.id == id }) { return pinned }
        return windows.max { $0.usedFraction < $1.usedFraction }
    }

    /// The limit the second ring shows: **the fullest of the ring's own model
    /// group**, or of everything else where the group has nothing more.
    ///
    /// The group comes first because a provider can report two independent
    /// budgets. Antigravity reports four windows — a five-hour and a weekly
    /// for "Gemini", and the same pair for "Claude and GPT" — and they are
    /// separate pools. Pairing the ring's weekly Gemini figure with a
    /// five-hour Claude one puts two unrelated budgets on one mark: neither
    /// number says anything about the other, and the reader has no way to
    /// tell they are being mixed. Same group, and the two rings answer one
    /// question — how much of *this* pool is gone, over five hours and over
    /// the week.
    ///
    /// Claude Code falls out of the same rule for free: its five-hour and
    /// weekly limits are unscoped, so they are each other's group, and the
    /// model-scoped weekly is left to the card.
    ///
    /// The fallback matters for the provider whose ring is the only window in
    /// its group — better a second limit from elsewhere than an empty ring.
    /// Stated as "fullest" rather than "the weekly one" so it needs no table
    /// of which window each provider considers its long one, and so it keeps
    /// working when the ring is pinned.
    ///
    /// Nil when the provider reports one limit. An empty second ring reads as
    /// a limit at zero, or as a fault.
    func secondWindow(preferring id: String? = nil) -> UsageWindow? {
        guard let headline = headlineWindow(preferring: id), windows.count > 1 else { return nil }

        let rest = windows.filter { $0.id != headline.id }
        let sameGroup = rest.filter { $0.scope == headline.scope }
        // `max(by:)` keeps the first of equals, so a rail of untouched windows
        // stays in the provider's own order rather than shuffling between
        // passes.
        return (sameGroup.isEmpty ? rest : sameGroup).max { $0.usedFraction < $1.usedFraction }
    }

    static func unavailable(_ provider: Provider, reason: Unavailability) -> ProviderUsage {
        unavailable(AccountKey(provider), reason: reason)
    }

    static func unavailable(_ account: AccountKey, reason: Unavailability) -> ProviderUsage {
        ProviderUsage(
            account: account,
            windows: [],
            observedAt: nil,
            state: .unavailable(reason),
            plan: nil,
            creditBalance: nil
        )
    }
}

extension UsageWindow {
    /// The longest length a reply may state for a window: ten years.
    static let longestLength = 10 * 366 * 86_400

    /// `count` units of `unitSeconds` each, or nil when that overflows or runs
    /// past any plausible window.
    ///
    /// **A malformed reply drops the window; it does not stop the app.** Four
    /// readers multiplied a stated duration by its unit unchecked, and a
    /// count near `Int.max` — which decodes as an `Int` without complaint —
    /// trapped, ending the whole process rather than one provider's reading.
    static func length(_ count: Int, unitSeconds: Int) -> Int? {
        guard count > 0, unitSeconds > 0 else { return nil }
        let (seconds, overflow) = count.multipliedReportingOverflow(by: unitSeconds)
        guard !overflow, seconds <= longestLength else { return nil }
        return seconds
    }
}
