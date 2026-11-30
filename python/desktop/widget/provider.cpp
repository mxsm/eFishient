#include <windows.h>
#include <shlobj.h>
#include <shellapi.h>
#include <wincrypt.h>
#include <winrt/Windows.Foundation.Collections.h>
#include <winrt/Windows.Data.Json.h>
#include <winrt/Microsoft.Windows.Widgets.Providers.h>
#include <atomic>
#include <chrono>
#include <cmath>
#include <filesystem>
#include <map>
#include <mutex>
#include <string>
#include <vector>

namespace fs = std::filesystem;
namespace json = winrt::Windows::Data::Json;
namespace widgets = winrt::Microsoft::Windows::Widgets::Providers;
using winrt::hstring;
using namespace std::chrono_literals;

static constexpr GUID ProviderId{0xdc2cc940, 0x8437, 0x40d4, {0x81,0xeb,0x44,0xc3,0x98,0x5e,0xbd,0xd5}};
static constexpr wchar_t Definition[] = L"StackLampStatus";
template<typename F> struct OnExit {
    F action;
    ~OnExit() { action(); }
};
template<typename F> OnExit(F) -> OnExit<F>;

static std::string ReadFileBytes(fs::path const& path, DWORD maxBytes) {
    winrt::file_handle handle{CreateFileW(path.c_str(), GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                                    nullptr, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, nullptr)};
    if (!handle) return {};
    LARGE_INTEGER size{};
    if (!GetFileSizeEx(handle.get(), &size) || size.QuadPart < 1 || size.QuadPart > maxBytes) return {};
    std::string result(static_cast<size_t>(size.QuadPart), '\0');
    DWORD count{};
    if (!ReadFile(handle.get(), result.data(), static_cast<DWORD>(result.size()), &count, nullptr) ||
        count != result.size()) return {};
    return result;
}

static fs::path SnapshotFile() {
    wchar_t* path = nullptr;
    winrt::check_hresult(SHGetKnownFolderPath(FOLDERID_LocalAppData, KF_FLAG_NO_PACKAGE_REDIRECTION,
                                             nullptr, &path));
    OnExit release{[&] { CoTaskMemFree(path); }};
    return fs::path(path) / L"StackLamp" / L"lock-widget.json";
}

static fs::path Pictures() {
    std::wstring path(32768, L'\0');
    DWORD length = GetModuleFileNameW(nullptr, path.data(), static_cast<DWORD>(path.size()));
    if (!length || length >= path.size()) return {};
    path.resize(length);
    return fs::path(path).parent_path() / L"Assets";
}

struct Status {
    std::wstring label, detail, pose, color;
    bool operator==(Status const& other) const {
        return label == other.label && detail == other.detail && pose == other.pose && color == other.color;
    }
};

static Status ReadStatus(fs::path const& file) {
    Status const stale{L"状态未更新", L"等待 eFishient 更新", L"offline", L"default"};
    try {
        auto bytes = ReadFileBytes(file, 16384);
        if (bytes.compare(0, 3, "\xef\xbb\xbf") == 0) bytes.erase(0, 3);
        auto obj = json::JsonObject::Parse(winrt::to_hstring(bytes));
        if (obj.GetNamedNumber(L"v") != 1) return stale;
        if (!obj.GetNamedBoolean(L"enabled")) return {L"已关闭", L"锁屏状态显示已关闭", L"offline", L"default"};
        auto epoch = std::chrono::system_clock::now().time_since_epoch();
        double age = std::chrono::duration<double>(epoch).count() - obj.GetNamedNumber(L"updatedUtc");
        if (!std::isfinite(age) || age < -15 || age > 90) return stale;
        if (!obj.GetNamedBoolean(L"online", true)) return {L"已离线", L"接收器未连接", L"offline", L"default"};
        struct Category { wchar_t const* key; wchar_t const* label; wchar_t const* shortLabel; wchar_t const* color; };
        constexpr Category categories[] = {
            {L"attention", L"待确认", L"待确认", L"attention"},
            {L"working", L"执行中", L"执行", L"good"},
            {L"waiting", L"思考中", L"思考", L"warning"},
            {L"stopped", L"已结束", L"结束", L"default"}
        };
        Status state{L"暂无会话", L"等待选中的 Codex 会话", L"offline", L"default"};
        for (auto const& c : categories) {
            double number = obj.GetNamedNumber(c.key);
            if (number < 0 || number > 100000 || std::floor(number) != number) return stale;
            if (!number) continue;
            if (state.pose == L"offline") {
                state = {c.label, L"", c.key, c.color};
            }
            if (!state.detail.empty()) state.detail += L" · ";
            state.detail += c.shortLabel;
            state.detail += L" " + std::to_wstring(static_cast<int>(number));
        }
        if (state.pose == L"working") {
            auto kind = obj.GetNamedString(L"toolKind", L"");
            if (kind == L"local" || kind == L"network") state.pose = kind;
        }
        return state;
    } catch (winrt::hresult_error const&) { return stale; }
}

static std::wstring PictureUri(std::wstring const& pose) {
    static std::map<std::wstring, std::wstring> cache;
    auto cached = cache.find(pose);
    if (cached != cache.end()) return cached->second;
    auto bytes = ReadFileBytes(Pictures() / (L"State-" + pose + L".png"), 128 * 1024);
    if (bytes.empty()) return {};
    DWORD length{};
    constexpr DWORD format = CRYPT_STRING_BASE64 | CRYPT_STRING_NOCRLF;
    auto ptr = reinterpret_cast<BYTE const*>(bytes.data());
    if (!CryptBinaryToStringW(ptr, static_cast<DWORD>(bytes.size()), format, nullptr, &length)) return {};
    std::wstring encoded(length, L'\0');
    if (!CryptBinaryToStringW(ptr, static_cast<DWORD>(bytes.size()), format, encoded.data(), &length)) return {};
    encoded.resize(length);
    auto uri = L"data:image/png;base64," + encoded;
    cache.emplace(pose, uri);
    return uri;
}

struct Card { hstring layout, data; };
static Card Render(Status const& status) {
    std::wstring picture = PictureUri(status.pose);
    auto layout = std::wstring(LR"({"type":"AdaptiveCard","version":"1.5","body":[{"type":"ColumnSet","columns":[)");
    if (!picture.empty()) layout += LR"({"type":"Column","width":"auto","verticalContentAlignment":"Center","items":[{"type":"Image","url":"${image}","altText":"","width":"56px","height":"56px"}]},)";
    layout += LR"({"type":"Column","width":"stretch","verticalContentAlignment":"Center","items":[{"type":"TextBlock","text":"${headline}","color":"${tone}","weight":"Bolder","size":"Large","wrap":true}]}]},{"type":"TextBlock","text":"${detail}","spacing":"Small","wrap":true}]})";
    json::JsonObject data;
    data.Insert(L"headline", json::JsonValue::CreateStringValue(status.label));
    data.Insert(L"tone", json::JsonValue::CreateStringValue(status.color));
    data.Insert(L"detail", json::JsonValue::CreateStringValue(status.detail));
    if (!picture.empty()) data.Insert(L"image", json::JsonValue::CreateStringValue(picture));
    return {hstring(layout), data.Stringify()};
}

struct Instance {
    bool active = true, sent = false;
    unsigned revision = 0;
    Status last;
};
static std::mutex guard;
static std::map<hstring, Instance> instances;
static winrt::handle wake{CreateEventW(nullptr, FALSE, FALSE, nullptr)};
static std::atomic<long> objects{0};
static std::atomic<long> locks{0};

static void Track(widgets::WidgetContext const& context, bool active) {
    if (context.DefinitionId() != Definition) return;
    auto id = context.Id();
    std::scoped_lock lock(guard);
    auto& item = instances[id];
    item.active = active;
    item.sent = false;
    ++item.revision;
    SetEvent(wake.get());
}

struct Provider : winrt::implements<Provider, widgets::IWidgetProvider> {
    Provider() { ++objects; }
    ~Provider() { --objects; SetEvent(wake.get()); }
    void CreateWidget(widgets::WidgetContext const& c) { Track(c, true); }
    void Activate(widgets::WidgetContext const& c) { Track(c, true); }
    void OnWidgetContextChanged(widgets::WidgetContextChangedArgs const& args) {
        auto c = args.WidgetContext(); Track(c, c.IsActive());
    }
    void OnActionInvoked(widgets::WidgetActionInvokedArgs const&) {}
    void Deactivate(hstring const& id) {
        std::scoped_lock lock(guard);
        if (auto it = instances.find(id); it != instances.end()) it->second.active = false;
        SetEvent(wake.get());
    }
    void DeleteWidget(hstring const& id, hstring const&) {
        std::scoped_lock lock(guard);
        instances.erase(id);
        SetEvent(wake.get());
    }
};

struct Factory : winrt::implements<Factory, IClassFactory> {
    HRESULT __stdcall CreateInstance(IUnknown* outer, REFIID iid, void** out) noexcept final {
        if (!out) return E_POINTER;
        *out = nullptr;
        if (outer) return CLASS_E_NOAGGREGATION;
        try { return winrt::make_self<Provider>()->QueryInterface(iid, out); }
        catch (...) { return winrt::to_hresult(); }
    }
    HRESULT __stdcall LockServer(BOOL locked) noexcept final {
        if (locked) ++locks; else --locks;
        return S_OK;
    }
};

static void Output(hstring const& text) {
    auto bytes = winrt::to_string(text) + "\n";
    DWORD count{};
    WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), bytes.data(), static_cast<DWORD>(bytes.size()), &count, nullptr);
}

static void RunServer() {
    using clock = std::chrono::steady_clock;
    auto factory = winrt::make_self<Factory>();
    DWORD cookie{};
    winrt::check_hresult(CoRegisterClassObject(ProviderId, factory.get(), CLSCTX_LOCAL_SERVER,
                                               REGCLS_MULTIPLEUSE, &cookie));
    OnExit registered{[&] { CoRevokeClassObject(cookie); }};
    // Each activation can create a different provider object. All of them share this
    // worker. A COM callback resetting an instance during publication must get another update.
    auto file = SnapshotFile();
    auto lastUsed = clock::now();
    bool restored = false;
    while (true) {
        if (!restored) {
            try {
                auto infos = widgets::WidgetManager::GetDefault().GetWidgetInfos();
                for (auto const& info : infos) {
                    auto c = info.WidgetContext();
                    if (c.DefinitionId() == Definition) {
                        auto id = c.Id(); bool active = c.IsActive();
                        std::scoped_lock lock(guard);
                        instances.try_emplace(id, Instance{active});
                    }
                }
                restored = true;
            } catch (winrt::hresult_error const&) {}
        }
        bool pinned = false, visible = false;
        std::vector<std::pair<hstring, unsigned>> targets;
        Status state = ReadStatus(file);
        {
            std::scoped_lock lock(guard);
            pinned = !instances.empty();
            for (auto const& [id, item] : instances) {
                visible |= item.active;
                if (!item.sent || !(item.last == state)) targets.emplace_back(id, item.revision);
            }
        }
        if (!targets.empty()) {
            auto card = Render(state);
            for (auto const& [id, revision] : targets) {
                try {
                    widgets::WidgetUpdateRequestOptions options{id};
                    options.Template(card.layout);
                    options.Data(card.data);
                    widgets::WidgetManager::GetDefault().UpdateWidget(options);
                    std::scoped_lock lock(guard);
                    auto it = instances.find(id);
                    if (it != instances.end() && it->second.revision == revision) {
                        it->second.sent = true;
                        it->second.last = state;
                    }
                } catch (winrt::hresult_error const&) {}
            }
        }
        if (pinned || objects || locks) lastUsed = clock::now();
        else if (clock::now() - lastUsed > 20s) {
            winrt::check_hresult(CoSuspendClassObjects());
            bool idle;
            { std::scoped_lock lock(guard); idle = instances.empty() && objects == 0 && locks == 0; }
            if (idle) return;
            winrt::check_hresult(CoResumeClassObjects());
        }
        WaitForSingleObject(wake.get(), visible ? 2000 : 15000);
    }
}

int WINAPI wWinMain(HINSTANCE, HINSTANCE, PWSTR, int) {
    try {
        winrt::init_apartment(winrt::apartment_type::multi_threaded);
        int argc{};
        auto args = CommandLineToArgvW(GetCommandLineW(), &argc);
        if (!args) return 1;
        OnExit release{[&] { LocalFree(args); }};
        if (argc == 3 && wcscmp(args[1], L"--render-card") == 0) {
            auto card = Render(ReadStatus(args[2]));
            json::JsonObject result;
            result.Insert(L"template", json::JsonObject::Parse(card.layout));
            result.Insert(L"data", json::JsonObject::Parse(card.data));
            Output(result.Stringify());
            return 0;
        }
        if (argc == 2 && wcscmp(args[1], L"--probe") == 0) {
            auto infos = widgets::WidgetManager::GetDefault().GetWidgetInfos();
            Output(winrt::to_hstring(static_cast<unsigned>(infos.size())));
            return 0;
        }
        if (argc > 1) RunServer();
        else ShellExecuteW(nullptr, L"open", L"ms-settings:lockscreen", nullptr, nullptr, SW_SHOWNORMAL);
        return 0;
    } catch (winrt::hresult_error const& error) {
        return static_cast<int>(error.code());
    } catch (...) { return 1; }
}
