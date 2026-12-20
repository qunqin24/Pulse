// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// SiliconFlow's China platform (硅基流动, siliconflow.cn): the prepaid
/// balance in yuan.
///
/// **Read with the console's browser session, not a key.** SiliconFlow
/// retired the China `GET /v1/user/info` on 2026-08-14 and has announced no
/// replacement (its release notes), so a key has nothing to read the balance
/// from. The console at `cloud.siliconflow.cn` still shows it to a signed-in
/// browser, and this reads it the way the console does, in two requests with
/// the same session:
///
/// 1. `GET https://cloud.siliconflow.cn/me/expensebill`, the billing page.
///    Its body is not read: the page names the account it is showing in its
///    `x-subject-id` response header.
/// 2. `GET https://cloud.siliconflow.cn/walletd-server/api/v1/subject/profile/peek`
///    with that `x-subject-id` as a request header. `data.financialInfo.balance`
///    is the balance, an integer string in 10⁻¹² yuan.
///
/// The subject is asked for on every reading and never stored, so it can only
/// ever go out with the session it came from.
///
/// **The session cookie** is `__SF_auth.session-token`, set on
/// `.siliconflow.cn`, so it is read from `siliconflow.cn` and kept to that
/// one cookie (and its Auth.js-style chunks, `.0`, `.1`, …, should it ever be
/// split; not seen). It is sent only to `cloud.siliconflow.cn`.
///
/// The balance is as reported, a negative one included. SiliconFlow states no
/// allowance, so any ring is the shared `BalanceRing`'s, never SiliconFlow's.
///
/// The shapes are second-hand — taken from CodexBar's SiliconFlow web plugin
/// and its tests (MIT, PR #5023), whose contributor checked a personal account
/// — not from a captured reply, and the tests say so.
///
/// **Left out:** the wallet's `available`, `recharged` and `used` figures
/// (no gift and paid split is reported, and the cumulative totals are not a
/// spend Pulse could place); organisation subjects and switching between
/// them; vouchers.
extension ProviderProfile {
    static let siliconFlowChina = ProviderProfile(
        displayName: "SiliconFlow (China)",
        billing: .api,
        iconResource: "siliconcloud",
        brandColour: 0x6E29F5,
        credential: .sessionCookie(host: "siliconflow.cn", cookies: SiliconFlowChinaUsageService.cookies),
        accessDescription: {
            .localized("Uses a browser session you import in Settings. Importing may ask for browser Keychain access.")
        },
        keySubtitle: {
            .localized("Copied from your browser. To paste it by hand, copy the Cookie header of a request to cloud.siliconflow.cn. Stored encrypted on this Mac.")
        },
        reportsSpendableBalance: true,
        spendingIsWatchedLocally: false,
        setupSlug: "siliconflow-china",
        fetch: { await SiliconFlowChinaUsageService.fetch($0) }
    )
}

enum SiliconFlowChinaUsageService {
    static let origin = "https://cloud.siliconflow.cn"
    static let billingPage = URL(string: origin + "/me/expensebill")!
    static let wallet = URL(string: origin + "/walletd-server/api/v1/subject/profile/peek")!
    /// The session cookie, or the chunks Auth.js splits a large one into.
    static let cookies = ["__SF_auth.session-token|__SF_auth.session-token.*"]
    /// What the China platform prices in. The reply names none.
    static let currency = "CNY"

    static func fetch(_ context: ProfileContext, session: URLSession? = nil, now: Date = ProviderInputs.current.now()) async -> ProviderUsage {
        guard let cookie = context.trimmedCredential.flatMap(cookieHeader) else {
            return context.unavailable(.sessionMissing)
        }

        // The billing page answers a session that is not signed in with a
        // redirect to account.siliconflow.cn, which is not followed and reads
        // as the session expired (`ProfileHTTP.classify`).
        var page = request(billingPage, cookie: cookie)
        page.setValue("text/html", forHTTPHeaderField: "Accept")
        let subject: String
        switch await ProfileHTTP.reply(for: page, session: session) {
        case .failure(let reason):
            return context.unavailable(reason)
        case .success(let reply):
            if case .failure(let reason) = ProfileHTTP.classify(reply, refused: .sessionExpired) {
                return context.unavailable(reason)
            }
            // A page without the header is not one Pulse knows how to read,
            // and nothing goes to the wallet without a subject.
            guard let found = subjectID(reply.header("x-subject-id")) else {
                return context.unavailable(.unreadableReply)
            }
            subject = found
        }

        var peek = request(wallet, cookie: cookie)
        peek.setValue("application/json", forHTTPHeaderField: "Accept")
        peek.setValue(billingPage.absoluteString, forHTTPHeaderField: "Referer")
        peek.setValue(subject, forHTTPHeaderField: "x-subject-id")
        switch await ProfileHTTP.data(for: peek, refused: .sessionExpired, session: session) {
        case .failure(let reason):
            return context.unavailable(reason)
        case .success(let data):
            return reading(from: data, context: context, now: now)
        }
    }

    /// The pasted or imported value as a header: `Cookie:` taken off, and
    /// kept to the session cookie. Nil when that is not there, or when the
    /// value is not one plain line — it goes into a header.
    static func cookieHeader(_ saved: String) -> String? {
        var header = saved.trimmingCharacters(in: .whitespacesAndNewlines)
        guard header.unicodeScalars.allSatisfy({ (32...126).contains($0.value) }) else { return nil }
        if header.lowercased().hasPrefix("cookie:") {
            header = String(header.dropFirst("cookie:".count)).trimmingCharacters(in: .whitespaces)
        }
        return ProviderProfile.keep(header, cookies: cookies)
    }

    /// The subject id the billing page named, if it is one: letters, digits,
    /// `_` and `-`, as every one seen so far. Anything else is not sent.
    static func subjectID(_ value: String?) -> String? {
        guard let value = value?.trimmingCharacters(in: .whitespaces),
              value.range(of: #"^[A-Za-z0-9_-]{1,128}$"#, options: .regularExpression) != nil
        else { return nil }
        return value
    }

    private static func request(_ url: URL, cookie: String) -> URLRequest {
        var request = URLRequest(url: url)
        request.setValue(cookie, forHTTPHeaderField: "Cookie")
        request.timeoutInterval = 15
        return request
    }

    /// The wallet's success code, the same as the platform's API used.
    private static let success = 20000

    /// `{ code, data: { financialInfo: { balance, available, recharged,
    /// used } } }`. Any other code is the service saying no; a balance that
    /// is not an integer string is unreadable, never zero.
    static func reading(from data: Data, context: ProfileContext, now: Date = ProviderInputs.current.now()) -> ProviderUsage {
        guard let root = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let code = root["code"] as? NSNumber, CFGetTypeID(code) != CFBooleanGetTypeID()
        else { return context.unavailable(.unreadableReply) }
        guard code.intValue == success else { return context.unavailable(.serverError) }
        guard let financial = (root["data"] as? [String: Any])?["financialInfo"] as? [String: Any],
              let balance = yuan(financial["balance"])
        else { return context.unavailable(.unreadableReply) }

        return context.reading(
            [],
            creditBalance: Money.reported(balance, code: currency),
            creditRemaining: ProviderUsage.CreditAmount(amount: balance, currency: currency),
            at: now
        )
    }

    /// An integer string in 10⁻¹² yuan (`"12500000000000"` is ¥12.50), as
    /// yuan. Worked out in `Decimal`, so a large balance is not rounded on
    /// the way. A number, a fraction or an empty string is no figure: the
    /// unit would be a guess.
    static func yuan(_ value: Any?) -> Double? {
        guard let text = value as? String,
              text.range(of: #"^-?\d{1,30}$"#, options: .regularExpression) != nil,
              let units = Decimal(string: text, locale: Locale(identifier: "en_US_POSIX"))
        else { return nil }
        // Through the decimal text, which `Double` rounds correctly;
        // `NSDecimalNumber.doubleValue` is off in the last place.
        let yuan = units * Decimal(sign: .plus, exponent: -12, significand: 1)
        guard let amount = Double(yuan.description), amount.isFinite else { return nil }
        return amount
    }
}
