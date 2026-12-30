<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="Docs/images/pulse-dark.webp">
    <img src="Docs/images/pulse-light.webp" width="100%" alt="Pulse">
  </picture>
</h1>

<p align="center">
  <sub><a href="README.md">English</a> · <a href="README.zh-CN.md">简体中文</a> · <a href="README.zh-Hant.md">繁體中文</a> · <a href="README.ja.md">日本語</a> · <b>한국어</b> · <a href="README.ru.md">Русский</a></sub>
</p>

<p align="center">
  <b>화면 가장자리에서 AI 코딩 도구의 한도를 확인하세요</b><br>
  링에 포인터를 올리면 Claude Code, Codex, Grok Build의 남은 사용량과 초기화 시각이 표시됩니다.
</p>

<p align="center">
  <a href="https://github.com/qunqin24/Pulse/releases/latest"><img src="https://img.shields.io/badge/macOS%20%EB%8B%A4%EC%9A%B4%EB%A1%9C%EB%93%9C-C6F135?style=for-the-badge&logo=apple&logoColor=171719" alt="macOS용 Pulse 다운로드"></a>
  <a href="https://github.com/qunqin24/Pulse/releases?q=prerelease%3Atrue"><img src="https://img.shields.io/badge/Windows%20%EB%AF%B8%EB%A6%AC%EB%B3%B4%EA%B8%B0-25262A?style=for-the-badge" alt="Windows용 Pulse 미리보기 다운로드"></a>
</p>

<p align="center">
  <a href="https://qunqin24.github.io/Pulse/ko/">데모</a> · <a href="#설치-및-빠른-시작">설치</a> · <a href="#주요-기능">주요 기능</a> · <a href="#지원-제공업체와-데이터-경로">지원 서비스 87개</a> · <a href="#개인정보와-보안">개인정보</a>
</p>

<p align="center">
  <img src="Docs/images/rings.png" width="800" alt="어두운 레일의 링: 낮은 사용량과 한도 근접, 남은 양 표시, 창 시계, 두 번째 한도, 작업 중 점, 로봇 캐릭터">
</p>

<p align="center">
  Pulse는 무료 오픈 소스 앱입니다. 선택한 서비스에 직접 연결하므로 별도의 Pulse 계정이 필요 없습니다.
</p>

## 설치 및 빠른 시작

### macOS 14 Sonoma 이상 · Apple 실리콘과 Intel 모두 지원

1. [Releases](https://github.com/qunqin24/Pulse/releases/latest)에서 최신 **`Pulse-x.y.z.dmg`**를 내려받습니다.
2. 디스크 이미지를 열고 **Pulse**를 `Applications` 폴더로 끌어다 놓습니다.
3. 처음 실행하면 모니터링할 서비스를 선택합니다. 처음에는 모두 선택되지 않으며, **완료**를 누른 뒤에만 선택한 서비스의 인증 정보를 읽고 사용량을 확인합니다. 선택 창을 닫으면 모니터링을 시작하지 않습니다. 설정에서 서비스를 켜도 됩니다. 업데이트 후에도 기존 선택은 유지되며, 새로 지원하는 서비스가 Mac에서 발견되면 한 번만 추가 여부를 묻습니다.
4. Pulse는 메뉴 막대에 있습니다. 메뉴 막대가 복잡하다면 플로팅 레일——또는 접힌 가느다란 선——을 오른쪽 클릭해 **설정…**을 고르세요. **설정 › 일반 › 단축키**에서 전역 단축키를 지정할 수도 있습니다.

> [!NOTE]
> **macOS 첫 실행(Gatekeeper)**:<br>
> Pulse는 Apple Developer 인증서가 없는 오픈 소스 프로젝트입니다. 첫 실행 시 macOS가 앱을 막을 수 있습니다:
> - **방법 1(GUI)**: Pulse를 실행하고 경고를 닫은 뒤, **시스템 설정 → 개인정보 보호 및 보안**을 열고 **그래도 열기**를 클릭합니다.
> - **방법 2(터미널)**:
>   ```bash
>   xattr -cr /Applications/Pulse.app
>   ```
>   *업데이트는 앱 안에서 Sparkle로 제공됩니다. 업데이트 후 macOS가 브라우저 키체인 접근을 다시 요청할 수 있습니다.*

### Windows 미리보기

<p align="center">
  <a href="https://github.com/qunqin24/Pulse/releases?q=prerelease%3Atrue"><img src="Sources/Pulse/Resources/windows-poster-ko.webp" width="620" alt="Windows의 Pulse: 화면 가장자리의 사용량 링과 열린 카드"></a>
</p>

같은 사용량 링, 서비스별 한도, 토큰 소비와 리포트를 64비트 Windows 10(버전 1809 이상)과 Windows 11에서 사용할 수 있습니다.

1. [미리보기 다운로드 페이지](https://github.com/qunqin24/Pulse/releases?q=prerelease%3Atrue)에서 **`Pulse-Windows-…-x64-Setup.exe`**를 내려받아 실행합니다. 관리자 권한은 필요 없습니다. 설치가 필요 없는 휴대용 버전도 있습니다.
2. 설치 프로그램에 코드 서명이 없어 "Windows의 PC 보호" 화면이 표시됩니다. **추가 정보**를 누른 다음 **실행**을 누르세요. Windows 11에서 스마트 앱 컨트롤이 켜져 있으면 Pulse가 차단됩니다.
3. 문제는 [#98](https://github.com/qunqin24/Pulse/issues/98)에 알려 주세요.

## 주요 기능

플로팅 패널을 사용하거나 메뉴 막대에만 사용량을 표시할 수 있습니다. SwiftUI로 만든 패널은 macOS 26에서 Liquid Glass를 지원합니다.

### 한눈에 보는 링

- **사용량을 따라가는 색**——초록에서 호박색, 빨강으로. 계정마다 원하는 색을 정할 수도 있습니다.
- **사용량 또는 남은 양**——`75% 사용` 또는 `25% 남음`. 창이 얼마나 지났는지 보여 주는 시계 호도 더할 수 있습니다.
- **실시간 활동**——에이전트가 일하는 동안 링 위에서 점이 돕니다. 계정 상태에 따라 움직이는 로봇도 표시할 수 있습니다. 모양은 Dominik Scholz의 Open Bot Avatar에 있는 23가지 중에서 고르고, 단색이나 털로 그릴 수 있습니다.

<p align="center">
  <img src="Docs/images/panel.png" width="40%" alt="링에 포인터를 올리면 모든 한도와 초기화 시각을 담은 카드가 열립니다">
  <img src="Docs/images/glass.webp" width="40%" alt="Liquid Glass로 표시한 같은 패널">
</p>

### 링을 가리키면 자세히

- **모든 한도와 초기화 시각**을 카드 한 장에. 막대는 이어진 형태와 나뉜 형태 중에서 고릅니다.
- **카드 내용**——계정마다 카드에 보일 것을 고릅니다: 요금제, 읽은 시각, 소진 예측, 사용량 추이, 한도별 추정 가치, Claude Code의 이번 주 제품별 비율, 이 Mac 기록으로 본 최근 사용량.
- **소진 속도 예측**——지금 속도면 창이 초기화되기 전에 다 쓸 때 알려 줍니다.
- **메뉴 막대**——가장 많이 쓴 링을 숫자, 작은 링, 나란한 한도로. 대시보드도 열 수 있습니다.

<p align="center">
  <img src="Docs/images/detailed-card.png" width="620" alt="같은 Codex 계정의 간단한 카드와 자세한 카드">
</p>

<details>
<summary>메뉴 막대와 대시보드 보기</summary>

<p align="center">
  <img src="Docs/images/menu-bar.png" width="620" alt="메뉴 막대의 표시(숫자, 작은 링, 나눠 보이는 한도)와 열린 메뉴 대시보드(막대는 목업)">
</p>

</details>

### 패널 위치와 알림

- **어디에나**——왼쪽, 오른쪽, 위, Dock 옆, 원하는 곳 어디든. 쓰지 않을 때는 가는 선으로 접힙니다.
- **고르는 알림**——한도가 선을 넘을 때, 다 썼을 때, 초기화, 주간 한도가 남은 채 초기화되기 직전, 초기화 쿠폰 만료 직전, 연달아 실패한 검사, 잔액 부족, 제공업체 장애.
- **여섯 가지 언어**——영어, 중국어 간체, 중국어 번체, 일본어, 한국어, 러시아어.
- **선택 기능**——전역 단축키, 활성 디스플레이 따라가기, 스크린샷에서 숨기기.

<details>
<summary>화면 가장자리에 고정하고 자동으로 접는 모습 보기</summary>

<p align="center">
  <img src="Docs/images/placement.png" width="620" alt="화면 위쪽에 붙은 레일과, 사용하지 않을 때 접힌 가는 띠">
</p>

<p align="center">
  <img src="Docs/images/demo.gif" width="230" alt="화면 가장자리에 붙은 Pulse 플로팅 레일">
</p>

</details>

### 이 Mac의 상태

- **배터리, CPU, GPU, 메모리, 네트워크 속도**——**설정 › 유틸리티**에서 고른 항목이 플로팅 패널의 서비스 뒤에 표시됩니다.
- **포인터를 올려 자세히 보기**——배터리 남은 시간, 연결된 Bluetooth 기기의 배터리, 가장 많이 사용하는 앱, 최근 1분간의 다운로드와 업로드 속도.
- **업데이트 간격 선택**——1~10초마다 업데이트합니다. 현재는 macOS만 지원합니다.

<p align="center">
  <img src="Docs/images/utilities.png" width="620" alt="서비스 뒤에 표시되는 배터리, CPU, GPU, 메모리, 네트워크 속도와 CPU·메모리·네트워크 속도 카드">
</p>

### 토큰 사용량과 사용 보고서

- **토큰 사용량**——54개 로컬 클라이언트가 쓴 양을 공개 API 가격으로 추정해 일, 모델, 에이전트별로, 원하는 기간으로. 모델 가격은 직접 설정할 수도 있습니다.
- **원하는 통화로 보는 추정 금액**——미국 달러, 중국 위안, 홍콩 달러, 신대만 달러, 일본 엔, 대한민국 원, 러시아 루블.
- **사용량 리포트**——같은 기록으로 만드는 하루, 한 주, 한 달, 한 해의 공유용 카드.
- **올해 돌아보기**——AI와 함께한 한 해를 애니메이션 이야기로. 12월 1일부터 다음 해 1월 30일까지.

<p align="center">
  <img src="Docs/images/recap.png" width="620" alt="한 주, 한 달, 한 해의 회고 카드">
</p>

<details>
<summary>토큰 사용량 세부 내역 보기</summary>

<p align="center">
  <img src="Docs/images/spend.webp" width="47%" alt="토큰 사용량: 합계, 종류별 토큰, 일별 패턴">
  &nbsp;&nbsp;
  <img src="Docs/images/spend-history.webp" width="47%" alt="토큰 사용량: 일별, 월별, 에이전트별">
</p>

</details>

### 서비스 상태와 외부 연동

- **서비스 상태**——44개 제공업체의 공식 상태 페이지, 장애가 나면 알림도.
- **연결 진단**——각 숫자의 출처와 서버가 보낸 응답 그대로.
- **깊이 쓰는 분께**——제공업체별 여러 계정, 직접 만든 데이터 원본을 더하는 확장, 스크립트용 `Pulse --json`.

<details>
<summary>서비스 상태와 연결 진단 보기</summary>

<p align="center">
  <img src="Docs/images/status-diagnostics.png" width="620" alt="제공업체 자체 상태 페이지의 서비스 상태와 연결 진단">
</p>

</details>

**모든 기능 자세히 보기**(영어): [Docs/features.md](Docs/features.md).

## 지원 제공업체와 데이터 경로

<p align="center">
  <a href="Docs/supported-services.md">
    <img src="Docs/icons/claude.svg" width="32" alt="Claude Code">
    <img src="Docs/icons/openai.svg" width="32" alt="Codex">
    <img src="Docs/icons/cursor.svg" width="32" alt="Grok Build (Cursor)">
    <img src="Docs/icons/github.svg" width="32" alt="GitHub Copilot">
    <img src="Docs/icons/kiro.svg" width="32" alt="Kiro">
    <img src="Docs/icons/antigravity.svg" width="32" alt="Antigravity">
    <img src="Docs/icons/grok.svg" width="32" alt="Grok">
    <img src="Docs/icons/deepseek.svg" width="32" alt="DeepSeek">
    <img src="Docs/icons/kimi.svg" width="32" alt="Kimi Code">
    <img src="Docs/icons/opencode.svg" width="32" alt="OpenCode Go">
  </a>
</p>

사용률은 서비스에서 제공한 수치입니다. Pulse는 추정치를 따로 표시하며 데이터가 없을 때 임의로 값을 채우지 않습니다.

서비스에 따라 사용량 API, 편집기의 로그인 정보, 로컬 언어 서버 또는 직접 입력한 키를 사용합니다. [87개 서비스별 연결 방법 보기](Docs/supported-services.md)(영어).

## 개인정보와 보안

- **Pulse 계정도 서버도 없음**——여러분의 Mac이 여러분 자신의 로그인으로 사용 중인 서비스에 연결합니다.
- **연결은 여섯 가지뿐, 모두 여기에**——그 서비스들, 그 공개 상태 페이지, 모델 가격을 가져오는 [models.dev](https://models.dev), 미국 달러가 아닌 통화를 골랐을 때만 쓰는 [ExchangeRate-API](https://www.exchangerate-api.com), 업데이트와 업데이트 후 개발자의 메시지에 쓰는 GitHub/Sparkle, GitHub에 연결할 수 없을 때만 쓰는 업데이트 미러 [`update.qunqin.org`](Docs/update-mirror.md)(개발자가 운영).
- **키는 암호화되어 이 Mac에만 저장되고**, Pulse가 읽는 로컬 사용 기록도 Mac 밖으로 나가지 않습니다.

[자세히](Docs/features.md#privacy-and-security)(영어).

## 소스에서 빌드

Pulse는 **macOS 14 이상**에서 실행됩니다. 소스에서 빌드하려면 **macOS 26 SDK**가 포함된 전체 **Xcode**와 [rustup](https://rustup.rs/)으로 설치한 Rust 안정 버전이 필요합니다.

```bash
# 저장소 복제
git clone https://github.com/qunqin24/Pulse.git
cd Pulse
rustup target add aarch64-apple-darwin x86_64-apple-darwin

# 앱 번들 빌드
./Scripts/bundle.sh

# 실행
open build.noindex/Pulse.app
```

번들 없이 실행하려면 `bash Scripts/build-rust.sh`를 실행한 다음 `swift run Pulse`를 실행하세요. 알림과 앱 내 업데이트는 번들 앱에서만 동작합니다. 툴체인 설정은 [Docs/build-from-source.md](Docs/build-from-source.md)를 참고하세요. 릴리스 배포: [Docs/releasing.md](Docs/releasing.md).

## 기여

저장소 문서가 어떻게 조직되는지, 무엇이 퇴행하면 안 되는지, 올바른 페이지를 어떻게 갱신하는지: [CONTRIBUTING.md](CONTRIBUTING.md). 주제별 문서 지도: [Docs/README.md](Docs/README.md).

## 디자인 출처

Pulse는 2026년 8월 [**Vinz**(@hivinz_)](https://x.com/hivinz_/status/2092996055248126353)가 X에 공유한 UI 콘셉트에서 영감을 받았습니다. Pulse는 독립적인 구현이며, 인터랙션, 기능, 애니메이션, 시각적 디테일은 모두 자체적으로 만든 것입니다. Vinz는 Pulse와 아무런 제휴 관계가 없으며 책임지지 않습니다.

## 기여자

Pulse에 기여해 주신 모든 분께 감사드립니다.

<a href="https://github.com/qunqin24/Pulse/graphs/contributors">
  <img src="https://contrib.rocks/image?repo=qunqin24/Pulse" alt="Pulse 기여자" />
</a>

## Pulse 후원하기

<p align="center">
  <a href="https://github.com/qunqin24/Pulse/releases/latest"><img src="https://img.shields.io/github/v/release/qunqin24/Pulse?label=%EC%B5%9C%EC%8B%A0%20%EB%A6%B4%EB%A6%AC%EC%8A%A4&color=black" alt="최신 릴리스"></a>
  <a href="https://github.com/qunqin24/Pulse/releases"><img src="https://img.shields.io/github/downloads/qunqin24/Pulse/total?label=%EB%8B%A4%EC%9A%B4%EB%A1%9C%EB%93%9C&color=black" alt="다운로드 수"></a>
  <a href="https://github.com/qunqin24/Pulse/stargazers"><img src="https://img.shields.io/github/stars/qunqin24/Pulse?label=%EC%8A%A4%ED%83%80&color=black" alt="GitHub 스타"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/%EB%9D%BC%EC%9D%B4%EC%84%A0%EC%8A%A4-Apache%202.0-blue" alt="Apache 2.0 라이선스"></a>
</p>

<p align="center">
  <sub>Pulse는 무료 오픈 소스로, 여가 시간에 만들고 업데이트합니다.<br>갑작스러운 레이트 리밋에서 구해줬다면, 작성자에게 커피 한 잔을 사주세요.</sub>
</p>

<p align="center">
  <a href="https://afdian.com/a/qunqin"><img src="https://img.shields.io/badge/Afdian-%EC%BB%A4%ED%94%BC_%ED%95%9C_%EC%9E%94-946CE6?style=for-the-badge" alt="Afdian에서 Pulse 후원하기"></a><br>
  <a href="Docs/images/pulse-social.jpg">Pulse 포스터 공유하기</a>
</p>

## 라이선스

[Apache 2.0](LICENSE)에 따라 라이선스됩니다. 함께 포함된 서드파티 자산은 각자의 라이선스를 유지합니다. 자세한 내용은 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)를 참고하세요.

## Star 추이

<a href="https://star-history.com/#qunqin24/Pulse&Date">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=qunqin24/Pulse&type=Date&theme=dark" />
    <source media="(prefers-color-scheme: light)" srcset="https://api.star-history.com/svg?repos=qunqin24/Pulse&type=Date" />
    <img alt="Star History Chart" src="https://api.star-history.com/svg?repos=qunqin24/Pulse&type=Date" />
  </picture>
</a>
