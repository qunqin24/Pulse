# 명령줄: `Pulse --json`

`Pulse --json`은 마지막으로 읽은 값을 JSON으로 출력합니다. 상태 막대, 프롬프트, 스크립트에서 사용합니다. 이 페이지에서는 실행 방법과 모든 필드를 설명합니다.

## 실행

```bash
/Applications/Pulse.app/Contents/MacOS/Pulse --json
```

실행 중인 앱이 마지막으로 저장한 내용을 출력합니다. 제공업체에 연결하지 않고 인증 정보를 열지 않으며 아무것도 바꾸지 않으므로 몇 초마다 실행해도 됩니다.

- 앱이 실행 중이 아니면 값이 바뀌지 않습니다. `ageSeconds`를 확인하세요.
- 패널에 표시되는 계정만 패널 순서대로 나열합니다.
- 한 번도 실행하지 않았으면 목록이 비어 있습니다.
- 출력은 번역하지 않습니다. 직접 붙인 이름과 확장의 문구는 예외입니다.

## 최상위 필드

| 필드 | 의미 |
| --- | --- |
| `generatedAt` | 생성 시각(ISO 8601) |
| `accounts` | 계정마다 객체 하나 |

## 계정

값이 없는 필드는 생략합니다.

| 필드 | 의미 |
| --- | --- |
| `id` | `claudeCode`, 추가 계정은 `claudeCode#<slot>`, 확장은 `extension#<id>` |
| `provider` | 제공업체 식별자. 확장은 모두 `extension` |
| `name` | 제품 이름. 확장은 `Extension` |
| `label` | 표시할 이름: 직접 붙인 이름, 확장 이름 또는 제품 이름 |
| `plan` | 요금제 이름(알려 주는 경우) |
| `creditBalance` | 잔액 표시 문자열(알려 주는 경우) |
| `unitBalance` | 통화가 아닌 단위의 잔액: `amount`, `unit`(credits, points, HC), 예약분은 `reserved` |
| `observedAt` | 읽은 시각. 값이 없으면 생략 |
| `ageSeconds` | `generatedAt` − `observedAt` |
| `source` | 가져온 방법(아래) |
| `settingsURL` | 이 계정의 설정을 여는 `pulse://` 링크 |
| `headline` | 링에 표시하는 한도 |
| `windows` | 모든 한도 |
| `metrics` | 확장의 지표. 없으면 생략 |

`source` 값은 `endpoint`, `statusLine`, `desktopSession`, `appServer`, `kiroACP`, `languageServer`, `webSession`, `arkCLI`, `antigravityCLI`, `appCache`, `extension`입니다. 알 수 없는 값이 있어도 처리를 계속하세요.

## headline

| 필드 | 의미 |
| --- | --- |
| `windowId` | 해당 한도의 `id` |
| `usedPercent` | 정수, 링과 같은 값 |
| `exhausted` | 제공업체가 소진이라고 알렸는지 |
| `resetsAt` | 초기화 시각(아는 경우) |

## windows

| 필드 | 의미 |
| --- | --- |
| `id` | 한도 식별자 |
| `kind` | `fiveHour`, `daily`, `weekly`, `monthly`, `spend`, `balance`, `messages`, `topUp`, `credits`, `sharedCredits`, `planCredits`, `dedicatedCredits`, `rewardCredits` 또는 `other:<초>` |
| `scope` | 해당 제품이나 모델 그룹(있으면) |
| `label` | 확장이 붙인 한도 이름 |
| `usedPercent` | 표시용 정수. 조금이라도 쓰면 0보다 크고, 다 쓰기 전에는 100 미만 |
| `usedFraction` | 반올림하지 않은 값. 1이면 소진 |
| `exhausted` | 제공업체의 보고를 따름. `usedPercent >= 100`과 다름 |
| `windowSeconds` | 기간 길이 |
| `reportsLength` | `false`면 `windowSeconds`를 실제 길이로 취급하지 마세요 |
| `estimated` | 한도 총량을 Pulse가 추정했으면 `true` |
| `estimatedFrom` | `planPrice`, `sinceTopUp`, `yourBudget` |
| `resetsAt` | 초기화 시각(아는 경우) |
| `expiresAt` | 일부나 전부가 소멸하는 시각(초기화가 아님) |
| `expiringAmount` | 그때 소멸하는 양 |

`kind`가 `balance`인 항목은 선불 잔액이며 한도가 아니고 초기화되지 않습니다.

## metrics

| 필드 | 의미 |
| --- | --- |
| `id`, `label`, `unit` | 확장이 지정한 그대로. `unit`은 없을 수 있음 |
| `value` | 반올림하지 않은 값 |
| `history` | 오래된 순서의 `{ "t", "v" }` 점. 없으면 생략 |

## jq 예제

`brew install jq`로 `jq`를 설치합니다. 아래의 `Pulse`는 위 전체 경로를 뜻합니다.

```bash
# 계정마다 한 줄
Pulse --json | jq -r '.accounts[] | "\(.label) \(.headline.usedPercent // "–")%"'

# 모든 계정 중 가장 많이 쓴 한도
Pulse --json | jq -r '[.accounts[] | select(.headline) | {n: .label, p: .headline.usedPercent}]
  | max_by(.p) | "\(.n) \(.p)%"'

# 30분보다 오래된 계정
Pulse --json | jq -r '.accounts[] | select((.ageSeconds // 1e9) > 1800) | .label'
```

이후 버전에서 필드가 늘어날 수 있으니 쓰지 않는 필드는 무시하세요. 준비된 스크립트는 [연동](integrations.md)을 참고하세요.
