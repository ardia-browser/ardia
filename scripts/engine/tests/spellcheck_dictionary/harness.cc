#include <cstdio>
#include <memory>
#include <string>
#include <utility>
#include <vector>

#include "prelude.h"

namespace helium_before {
#include "before.inc"
}

namespace ardia_after {
#include "after.inc"
}

namespace service_common {

using SpellcheckURLFn = GURL (*)(const PrefService&);

class HunspellObserver {
 public:
  virtual ~HunspellObserver() = default;
  virtual void OnHunspellDictionaryInitialized(const std::string& language) = 0;
};

class FakeHunspellDictionary {
 public:
  FakeHunspellDictionary(std::string language,
                         std::string platform_spellcheck_language,
                         content::BrowserContext* browser_context,
                         HunspellObserver* observer,
                         SpellcheckURLFn url_fn)
      : language_(std::move(language)),
        platform_spellcheck_language_(std::move(platform_spellcheck_language)),
        browser_context_(browser_context),
        url_fn_(url_fn) {
    (void)platform_spellcheck_language_;
    (void)observer;
  }

  ~FakeHunspellDictionary() { *alive_ = false; }

  void AddObserver(HunspellObserver* observer) { observer_ = observer; }

  void Load() {
    ++load_calls_;
    bdict_file_ = language_ + "-10-2.bdic";
    if (browser_context_ && browser_context_->defer_disk_check) {
      std::shared_ptr<bool> alive = alive_;
      browser_context_->pending_disk_checks.push_back([this, alive]() {
        if (!*alive) {
          return;
        }
        CompleteDiskCheck();
      });
      return;
    }
    CompleteDiskCheck();
  }

  void RetryDownloadDictionary(content::BrowserContext* browser_context) {
    if (file_valid_ || bdict_file_.empty()) {
      std::abort();
    }
    ++retry_calls_;
    browser_context_ = browser_context;
    DownloadDictionary(GetDictionaryURL());
  }

  bool IsReady() const { return file_valid_; }
  bool IsDownloadInProgress() { return download_status_ == DOWNLOAD_IN_PROGRESS; }
  bool IsDownloadFailure() { return download_status_ == DOWNLOAD_FAILED; }
  const std::string& GetLanguage() const { return language_; }
  int load_calls() const { return load_calls_; }
  int retry_calls() const { return retry_calls_; }

 private:
  enum DownloadStatus {
    DOWNLOAD_NONE,
    DOWNLOAD_IN_PROGRESS,
    DOWNLOAD_FAILED,
  };

  GURL GetDictionaryURL() const {
    if (!browser_context_ || !browser_context_->prefs) {
      return GURL("https://failed-getting-spellcheck.qjz9zk/");
    }
    return url_fn_(*browser_context_->prefs).Resolve(bdict_file_);
  }

  void CompleteDiskCheck() {
    if (browser_context_ && browser_context_->disk_files.contains(bdict_file_)) {
      file_valid_ = true;
      download_status_ = DOWNLOAD_NONE;
      if (observer_) {
        observer_->OnHunspellDictionaryInitialized(language_);
      }
      return;
    }
    if (browser_context_) {
      DownloadDictionary(GetDictionaryURL());
      return;
    }
    if (observer_) {
      observer_->OnHunspellDictionaryInitialized(language_);
    }
  }

  void DownloadDictionary(GURL url) {
    content::BrowserContext* context = browser_context_;
    browser_context_ = nullptr;
    download_status_ = DOWNLOAD_IN_PROGRESS;
    context->downloads.push_back(url.spec());
    if (context->defer_downloads) {
      std::shared_ptr<bool> alive = alive_;
      context->pending_downloads.push_back([this, alive, context, url]() {
        if (!*alive) {
          return;
        }
        CompleteDownload(context, url);
      });
      return;
    }
    CompleteDownload(context, url);
  }

  void CompleteDownload(content::BrowserContext* context, const GURL& url) {
    const bool allowed_host =
        url.spec().starts_with("https://redirector.gvt1.com/edgedl/chrome/dict/");
    if (allowed_host && context->online) {
      context->disk_files.insert(bdict_file_);
      download_status_ = DOWNLOAD_NONE;
      file_valid_ = true;
      if (observer_) {
        observer_->OnHunspellDictionaryInitialized(language_);
      }
    } else {
      download_status_ = DOWNLOAD_FAILED;
    }
  }

  std::string language_;
  std::string platform_spellcheck_language_;
  std::string bdict_file_;
  content::BrowserContext* browser_context_ = nullptr;
  HunspellObserver* observer_ = nullptr;
  SpellcheckURLFn url_fn_;
  std::shared_ptr<bool> alive_ = std::make_shared<bool>(true);
  DownloadStatus download_status_ = DOWNLOAD_NONE;
  bool file_valid_ = false;
  int load_calls_ = 0;
  int retry_calls_ = 0;
};

}

namespace service_before {

class SpellcheckService;

class SpellcheckHunspellDictionary
    : public service_common::FakeHunspellDictionary {
 public:
  SpellcheckHunspellDictionary(std::string language,
                               std::string platform_spellcheck_language,
                               content::BrowserContext* browser_context,
                               service_common::HunspellObserver* observer)
      : FakeHunspellDictionary(std::move(language),
                               std::move(platform_spellcheck_language),
                               browser_context,
                               observer,
                               &ardia_after::GetSpellcheckURL) {}
};

class SpellcheckService : public service_common::HunspellObserver {
 public:
  explicit SpellcheckService(content::BrowserContext* context)
      : context_(context) {
    PrefService* prefs = user_prefs::UserPrefs::Get(context_);
    pref_change_registrar_.Init(prefs);
    pref_change_registrar_.Add(
        spellcheck::prefs::kSpellCheckDictionaries,
        base::BindRepeating(&SpellcheckService::LoadDictionaries,
                            base::Unretained(this)));
    RegisterEnableObserverForTest();
    LoadDictionaries();
  }

  ~SpellcheckService() override;

  const std::vector<std::unique_ptr<SpellcheckHunspellDictionary>>&
  GetHunspellDictionaries() const {
    return hunspell_dictionaries_;
  }

  void OnHunspellDictionaryInitialized(const std::string& language) override {
    (void)language;
    InitForAllRenderers();
  }

  int init_calls() const { return init_calls_; }
  int last_ready_count() const { return last_ready_count_; }

 private:
  void RegisterEnableObserverForTest();
  void LoadDictionaries();

  void InitForAllRenderers() {
    ++init_calls_;
    last_ready_count_ = 0;
    if (pref_change_registrar_.prefs()->GetBoolean(
            spellcheck::prefs::kSpellCheckEnable)) {
      for (const auto& dictionary : hunspell_dictionaries_) {
        if (dictionary->IsReady()) {
          ++last_ready_count_;
        }
      }
    }
  }

  PrefChangeRegistrar pref_change_registrar_;
  raw_ptr<content::BrowserContext> context_;
  std::vector<std::unique_ptr<SpellcheckHunspellDictionary>>
      hunspell_dictionaries_;
  bool dictionaries_loaded_ = false;
  int init_calls_ = 0;
  int last_ready_count_ = 0;
};

#include "service_before.inc"

}

namespace service_after {

class SpellcheckService;

class SpellcheckHunspellDictionary
    : public service_common::FakeHunspellDictionary {
 public:
  SpellcheckHunspellDictionary(std::string language,
                               std::string platform_spellcheck_language,
                               content::BrowserContext* browser_context,
                               service_common::HunspellObserver* observer)
      : FakeHunspellDictionary(std::move(language),
                               std::move(platform_spellcheck_language),
                               browser_context,
                               observer,
                               &ardia_after::GetSpellcheckURL) {}
};

class SpellcheckService : public service_common::HunspellObserver {
 public:
  explicit SpellcheckService(content::BrowserContext* context)
      : context_(context) {
    PrefService* prefs = user_prefs::UserPrefs::Get(context_);
    pref_change_registrar_.Init(prefs);
    pref_change_registrar_.Add(
        spellcheck::prefs::kSpellCheckDictionaries,
        base::BindRepeating(&SpellcheckService::LoadDictionaries,
                            base::Unretained(this)));
    RegisterEnableObserverForTest();
    LoadDictionaries();
  }

  ~SpellcheckService() override;

  const std::vector<std::unique_ptr<SpellcheckHunspellDictionary>>&
  GetHunspellDictionaries() const {
    return hunspell_dictionaries_;
  }

  void OnHunspellDictionaryInitialized(const std::string& language) override {
    (void)language;
    InitForAllRenderers();
  }

  int init_calls() const { return init_calls_; }
  int last_ready_count() const { return last_ready_count_; }

 private:
  void RegisterEnableObserverForTest();
  void LoadDictionaries();

  void InitForAllRenderers() {
    ++init_calls_;
    last_ready_count_ = 0;
    if (pref_change_registrar_.prefs()->GetBoolean(
            spellcheck::prefs::kSpellCheckEnable)) {
      for (const auto& dictionary : hunspell_dictionaries_) {
        if (dictionary->IsReady()) {
          ++last_ready_count_;
        }
      }
    }
  }

  PrefChangeRegistrar pref_change_registrar_;
  raw_ptr<content::BrowserContext> context_;
  std::vector<std::unique_ptr<SpellcheckHunspellDictionary>>
      hunspell_dictionaries_;
  bool dictionaries_loaded_ = false;
  int init_calls_ = 0;
  int last_ready_count_ = 0;
};

#include "service_after.inc"

}

namespace {

int checks = 0;
int failures = 0;

void ExpectEq(const std::string& got,
              const std::string& want,
              const char* label) {
  ++checks;
  if (got == want) {
    return;
  }
  ++failures;
  std::printf("FAIL %s: got %s, want %s\n", label, got.c_str(), want.c_str());
}

void ExpectBool(bool got, bool want, const char* label) {
  ++checks;
  if (got == want) {
    return;
  }
  ++failures;
  std::printf("FAIL %s: got %s, want %s\n", label, got ? "true" : "false",
              want ? "true" : "false");
}

void ExpectInt(int got, int want, const char* label) {
  ++checks;
  if (got == want) {
    return;
  }
  ++failures;
  std::printf("FAIL %s: got %d, want %d\n", label, got, want);
}

std::string DownloadAt(const content::BrowserContext& context,
                       std::size_t index) {
  return index < context.downloads.size() ? context.downloads[index]
                                          : std::string("<missing>");
}

}

int main() {
  {
    PrefService prefs;
    prefs.SetBoolean("browser.enable_spellchecking", true);
    prefs.SetBoolean(prefs::kHeliumServicesEnabled, false);
    prefs.SetBoolean(prefs::kHeliumServicesConsented, false);
    prefs.SetBoolean(prefs::kHeliumSpellcheckEnabled, false);
    prefs.SetString(prefs::kHeliumServicesOrigin, "https://override.example");

    ExpectEq(
        helium_before::GetSpellcheckURL(prefs).Resolve("en-US-10-2.bdic").spec(),
        "https://services-disabled.qjz9zk/en-US-10-2.bdic",
        "reverted GetSpellcheckURL stays unresolvable when spellcheck enabled");
    ExpectEq(
        ardia_after::GetSpellcheckURL(prefs).spec(),
        "https://redirector.gvt1.com/edgedl/chrome/dict/",
        "patched GetSpellcheckURL returns Chromium dictionary base URL");
    ExpectEq(
        ardia_after::GetSpellcheckURL(prefs).Resolve("en-US-10-2.bdic").spec(),
        "https://redirector.gvt1.com/edgedl/chrome/dict/en-US-10-2.bdic",
        "patched GetSpellcheckURL resolves en-US bdic");
    ExpectEq(
        ardia_after::GetSpellcheckURL(prefs).Resolve("pt-BR-3-1.bdic").spec(),
        "https://redirector.gvt1.com/edgedl/chrome/dict/pt-BR-3-1.bdic",
        "patched GetSpellcheckURL resolves pt-BR bdic");
  }

  {
    PrefService prefs;
    prefs.SetBoolean("browser.enable_spellchecking", false);
    prefs.SetBoolean(prefs::kHeliumServicesEnabled, true);
    prefs.SetBoolean(prefs::kHeliumServicesConsented, true);
    prefs.SetBoolean(prefs::kHeliumSpellcheckEnabled, true);

    ExpectBool(ardia_after::ShouldAccessServices(prefs), false,
               "ShouldAccessServices stays false");
    ExpectBool(ardia_after::ShouldAccessDictionaryService(prefs), false,
               "ShouldAccessDictionaryService is false when spellcheck off");
    ExpectEq(
        ardia_after::GetSpellcheckURL(prefs).spec(),
        "https://services-disabled.qjz9zk",
        "patched GetSpellcheckURL returns dummy URL when spellcheck disabled");
  }

  {
    PrefService prefs;
    ExpectBool(ardia_after::ShouldAccessDictionaryService(prefs), false,
               "ShouldAccessDictionaryService is false when pref unregistered");
    ExpectEq(
        ardia_after::GetSpellcheckURL(prefs).spec(),
        "https://services-disabled.qjz9zk",
        "patched GetSpellcheckURL returns dummy URL when pref unregistered");

    prefs.SetInt("browser.enable_spellchecking", 1);
    ExpectBool(ardia_after::ShouldAccessDictionaryService(prefs), false,
               "ShouldAccessDictionaryService is false on non-bool pref");
  }

  {
    PrefService prefs;
    prefs.SetBoolean("browser.enable_spellchecking", true);
    prefs.SetBoolean(prefs::kHeliumServicesEnabled, true);
    prefs.SetBoolean(prefs::kHeliumServicesConsented, true);
    prefs.SetBoolean(prefs::kHeliumSpellcheckEnabled, true);

    ExpectBool(helium_before::ShouldAccessServices(prefs), false,
               "reverted ShouldAccessServices is false");
    ExpectEq(
        helium_before::GetSpellcheckURL(prefs).spec(),
        "https://services-disabled.qjz9zk",
        "reverted GetSpellcheckURL stays disabled even with Helium prefs true");
    ExpectBool(ardia_after::ShouldAccessServices(prefs), false,
               "patched ShouldAccessServices stays false");
    ExpectBool(ardia_after::ShouldAccessDictionaryService(prefs), true,
               "patched ShouldAccessDictionaryService is true when enabled");
  }

  {
    PrefService prefs;
    prefs.SetBoolean(spellcheck::prefs::kSpellCheckEnable, false);
    prefs.SetList(spellcheck::prefs::kSpellCheckDictionaries, {"en-US"});
    content::BrowserContext context;
    context.prefs = &prefs;

    service_before::SpellcheckService service(&context);
    ExpectInt(static_cast<int>(context.downloads.size()), 1,
              "reverted service attempts dummy download at disabled startup");
    ExpectEq(context.downloads[0],
             "https://services-disabled.qjz9zk/en-US-10-2.bdic",
             "reverted service hits dummy URL while disabled");
    ExpectBool(service.GetHunspellDictionaries()[0]->IsDownloadFailure(), true,
               "reverted service marks dictionary failed while disabled");

    prefs.SetBoolean(spellcheck::prefs::kSpellCheckEnable, true);
    ExpectInt(static_cast<int>(context.downloads.size()), 1,
              "reverted service never retries when re-enabled with unchanged list");
    ExpectBool(service.GetHunspellDictionaries()[0]->IsReady(), false,
               "reverted service leaves dictionary unavailable after re-enable");
    ExpectInt(service.last_ready_count(), 0,
              "reverted service initializes renderers with zero ready dictionaries");
  }

  {
    PrefService prefs;
    prefs.SetBoolean(spellcheck::prefs::kSpellCheckEnable, false);
    prefs.SetList(spellcheck::prefs::kSpellCheckDictionaries, {"en-US"});
    content::BrowserContext context;
    context.prefs = &prefs;

    service_after::SpellcheckService service(&context);
    ExpectInt(static_cast<int>(context.downloads.size()), 0,
              "patched service skips downloads at disabled startup");
    ExpectInt(service.GetHunspellDictionaries()[0]->load_calls(), 0,
              "patched service defers Load while disabled");
    ExpectBool(service.GetHunspellDictionaries()[0]->IsDownloadFailure(), false,
               "patched service does not mark dictionary failed while disabled");

    prefs.SetBoolean(spellcheck::prefs::kSpellCheckEnable, true);
    ExpectInt(static_cast<int>(context.downloads.size()), 1,
              "patched service downloads once when enabled with unchanged list");
    ExpectEq(context.downloads[0],
             "https://redirector.gvt1.com/edgedl/chrome/dict/en-US-10-2.bdic",
             "patched service fetches real Chromium dictionary URL on enable");
    ExpectBool(service.GetHunspellDictionaries()[0]->IsReady(), true,
               "patched service marks dictionary ready after enable");
    ExpectBool(service.GetHunspellDictionaries()[0]->IsDownloadFailure(), false,
               "patched service clears download failure after enable");
    ExpectInt(service.last_ready_count(), 1,
              "patched service delivers ready dictionary to renderers");

    prefs.SetBoolean(spellcheck::prefs::kSpellCheckEnable, false);
    prefs.SetBoolean(spellcheck::prefs::kSpellCheckEnable, true);
    ExpectInt(static_cast<int>(context.downloads.size()), 1,
              "toggling an already-ready dictionary does not re-download");
    ExpectInt(service.GetHunspellDictionaries()[0]->load_calls(), 1,
              "toggling an already-ready dictionary does not re-load");
  }

  {
    PrefService prefs;
    prefs.SetBoolean(spellcheck::prefs::kSpellCheckEnable, false);
    prefs.SetList(spellcheck::prefs::kSpellCheckDictionaries,
                  {"en-US", "pt-BR"});
    content::BrowserContext context;
    context.prefs = &prefs;
    context.disk_files.insert("en-US-10-2.bdic");

    service_after::SpellcheckService service(&context);
    ExpectInt(static_cast<int>(context.downloads.size()), 0,
              "multi-language disabled startup triggers no downloads");

    prefs.SetBoolean(spellcheck::prefs::kSpellCheckEnable, true);
    ExpectInt(static_cast<int>(context.downloads.size()), 1,
              "multi-language enable downloads only missing dictionary");
    ExpectEq(context.downloads[0],
             "https://redirector.gvt1.com/edgedl/chrome/dict/pt-BR-10-2.bdic",
             "multi-language enable downloads missing pt-BR dictionary");
    ExpectInt(service.last_ready_count(), 2,
              "multi-language enable delivers both dictionaries to renderers");
  }

  {
    PrefService prefs;
    prefs.SetBoolean(spellcheck::prefs::kSpellCheckEnable, true);
    prefs.SetList(spellcheck::prefs::kSpellCheckDictionaries, {"en-US"});
    content::BrowserContext context;
    context.prefs = &prefs;
    context.online = false;

    service_after::SpellcheckService service(&context);
    ExpectInt(static_cast<int>(context.downloads.size()), 1,
              "offline enabled startup attempts dictionary download");
    ExpectBool(service.GetHunspellDictionaries()[0]->IsDownloadFailure(), true,
               "offline download marks dictionary failed");

    prefs.SetBoolean(spellcheck::prefs::kSpellCheckEnable, false);
    context.online = true;
    prefs.SetBoolean(spellcheck::prefs::kSpellCheckEnable, true);
    ExpectInt(static_cast<int>(context.downloads.size()), 2,
              "re-enabling retries previously failed dictionary");
    ExpectInt(service.GetHunspellDictionaries()[0]->retry_calls(), 1,
              "re-enabling uses RetryDownloadDictionary for failed dictionary");
    ExpectBool(service.GetHunspellDictionaries()[0]->IsReady(), true,
               "retried dictionary becomes ready once online");
  }

  {
    PrefService prefs;
    prefs.SetBoolean(spellcheck::prefs::kSpellCheckEnable, true);
    prefs.SetList(spellcheck::prefs::kSpellCheckDictionaries, {"en-US"});
    content::BrowserContext context;
    context.prefs = &prefs;
    context.defer_disk_check = true;
    context.defer_downloads = true;

    service_before::SpellcheckService service(&context);
    ExpectInt(static_cast<int>(context.pending_disk_checks.size()), 1,
              "reverted service queues async disk check at enabled startup");
    prefs.SetBoolean(spellcheck::prefs::kSpellCheckEnable, false);
    context.RunPendingDiskChecks();
    ExpectInt(static_cast<int>(context.downloads.size()), 1,
              "reverted service starts dummy download when disk check finishes while disabled");
    ExpectEq(DownloadAt(context, 0),
             "https://services-disabled.qjz9zk/en-US-10-2.bdic",
             "reverted service hits dummy URL after disabling mid-disk-check");
    ExpectBool(service.GetHunspellDictionaries()[0]->IsDownloadInProgress(), true,
               "reverted service leaves dummy download in progress");

    prefs.SetBoolean(spellcheck::prefs::kSpellCheckEnable, true);
    context.RunPendingDownloads();
    ExpectInt(static_cast<int>(context.downloads.size()), 1,
              "reverted service does not retry when re-enabled before dummy failure");
    ExpectBool(service.GetHunspellDictionaries()[0]->IsReady(), false,
               "reverted service leaves dictionary unavailable after mid-disk-check race");
    ExpectBool(service.GetHunspellDictionaries()[0]->IsDownloadFailure(), true,
               "reverted service ends in download failure after mid-disk-check race");
  }

  {
    PrefService prefs;
    prefs.SetBoolean(spellcheck::prefs::kSpellCheckEnable, true);
    prefs.SetList(spellcheck::prefs::kSpellCheckDictionaries, {"en-US"});
    content::BrowserContext context;
    context.prefs = &prefs;
    context.defer_disk_check = true;
    context.defer_downloads = true;

    service_after::SpellcheckService service(&context);
    ExpectInt(service.GetHunspellDictionaries()[0]->load_calls(), 1,
              "enabled startup calls Load once while disk check is in flight");
    ExpectInt(static_cast<int>(context.pending_disk_checks.size()), 1,
              "enabled startup queues deferred disk check");

    prefs.SetBoolean(spellcheck::prefs::kSpellCheckEnable, false);
    context.RunPendingDiskChecks();
    ExpectInt(static_cast<int>(context.downloads.size()), 0,
              "completing deferred disk check while disabled starts zero requests");
    ExpectInt(static_cast<int>(context.pending_downloads.size()), 0,
              "completing deferred disk check while disabled queues zero downloads");
    ExpectBool(service.GetHunspellDictionaries()[0]->IsDownloadInProgress(), false,
               "deferred disk check completion while disabled leaves no download in progress");
    ExpectBool(service.GetHunspellDictionaries()[0]->IsDownloadFailure(), false,
               "deferred disk check completion while disabled marks no failure");

    prefs.SetBoolean(spellcheck::prefs::kSpellCheckEnable, true);
    ExpectInt(service.GetHunspellDictionaries()[0]->load_calls(), 1,
              "re-enabling after cancelling deferred disk check loads fresh dictionary once");
    context.RunPendingDiskChecks();
    ExpectInt(static_cast<int>(context.downloads.size()), 1,
              "re-enabling after deferred disk check starts one real download");
    ExpectEq(DownloadAt(context, 0),
             "https://redirector.gvt1.com/edgedl/chrome/dict/en-US-10-2.bdic",
             "re-enabling after deferred disk check uses Chromium dictionary URL");
    ExpectBool(service.GetHunspellDictionaries()[0]->IsDownloadInProgress(), true,
               "re-enabled download is in progress before completion");

    context.RunPendingDownloads();
    ExpectBool(service.GetHunspellDictionaries()[0]->IsReady(), true,
               "re-enabled dictionary becomes ready after download completes");
    ExpectInt(service.last_ready_count(), 1,
              "re-enabled dictionary is delivered to renderers");
  }

  {
    PrefService prefs;
    prefs.SetBoolean(spellcheck::prefs::kSpellCheckEnable, true);
    prefs.SetList(spellcheck::prefs::kSpellCheckDictionaries, {"en-US"});
    content::BrowserContext context;
    context.prefs = &prefs;
    context.defer_disk_check = true;

    service_after::SpellcheckService service(&context);
    ExpectInt(service.GetHunspellDictionaries()[0]->load_calls(), 1,
              "enabled startup calls Load once before rapid toggle");
    prefs.SetBoolean(spellcheck::prefs::kSpellCheckEnable, false);
    prefs.SetBoolean(spellcheck::prefs::kSpellCheckEnable, true);
    ExpectInt(service.GetHunspellDictionaries()[0]->load_calls(), 1,
              "rapid toggle while disk check is in flight does not double-load");
    context.RunPendingDiskChecks();
    ExpectInt(static_cast<int>(context.downloads.size()), 1,
              "rapid toggle cancels stale disk check so only one download runs");
    ExpectEq(DownloadAt(context, 0),
             "https://redirector.gvt1.com/edgedl/chrome/dict/en-US-10-2.bdic",
             "rapid toggle downloads from real Chromium dictionary URL");
    ExpectBool(service.GetHunspellDictionaries()[0]->IsReady(), true,
               "rapid toggle completes with dictionary ready");
  }

  {
    PrefService prefs;
    prefs.SetBoolean(spellcheck::prefs::kSpellCheckEnable, true);
    prefs.SetList(spellcheck::prefs::kSpellCheckDictionaries, {"en-US"});
    content::BrowserContext context;
    context.prefs = &prefs;
    context.defer_downloads = true;

    service_after::SpellcheckService service(&context);
    ExpectInt(static_cast<int>(context.downloads.size()), 1,
              "enabled startup starts async download");
    ExpectBool(service.GetHunspellDictionaries()[0]->IsDownloadInProgress(), true,
               "download stays in progress before completion");

    prefs.SetBoolean(spellcheck::prefs::kSpellCheckEnable, false);
    ExpectBool(service.GetHunspellDictionaries()[0]->IsDownloadInProgress(), false,
               "disabling cancels in-progress download");
    context.RunPendingDownloads();
    ExpectBool(service.GetHunspellDictionaries()[0]->IsReady(), false,
               "stale download callback after disable is ignored");

    context.defer_downloads = false;
    prefs.SetBoolean(spellcheck::prefs::kSpellCheckEnable, true);
    ExpectInt(static_cast<int>(context.downloads.size()), 2,
              "re-enabling after cancelled in-progress download starts fresh download");
    ExpectEq(DownloadAt(context, 1),
             "https://redirector.gvt1.com/edgedl/chrome/dict/en-US-10-2.bdic",
             "fresh download after cancel uses real Chromium dictionary URL");
    ExpectBool(service.GetHunspellDictionaries()[0]->IsReady(), true,
               "dictionary becomes ready after re-enabling cancelled download");
    ExpectInt(service.last_ready_count(), 1,
              "renderers receive ready dictionary after cancelled download recovers");
  }

  {
    PrefService prefs;
    prefs.SetBoolean(spellcheck::prefs::kSpellCheckEnable, false);
    prefs.SetList(spellcheck::prefs::kSpellCheckDictionaries, {"en-US"});
    content::BrowserContext context;
    context.prefs = &prefs;

    service_after::SpellcheckService service(&context);
    prefs.SetList(spellcheck::prefs::kSpellCheckDictionaries, {"en-US", "fr"});
    ExpectInt(static_cast<int>(context.downloads.size()), 0,
              "changing languages while disabled triggers no downloads");

    prefs.SetBoolean(spellcheck::prefs::kSpellCheckEnable, true);
    ExpectInt(static_cast<int>(context.downloads.size()), 2,
              "enabling downloads all updated languages");
    ExpectInt(service.last_ready_count(), 2,
              "enabling marks all updated languages ready");
  }

  {
    PrefService prefs;
    prefs.SetBoolean(spellcheck::prefs::kSpellCheckEnable, false);
    prefs.SetList(spellcheck::prefs::kSpellCheckDictionaries, {"en-US"});
    content::BrowserContext context;
    context.prefs = &prefs;

    auto service = std::make_unique<service_after::SpellcheckService>(&context);
    ExpectBool(
        service_after::DeferredDictionaryLoadServices().contains(service.get()),
        true, "disabled service registers deferred dictionary load");
    const service_after::SpellcheckService* destroyed_ptr = service.get();
    service.reset();
    ExpectBool(
        service_after::DeferredDictionaryLoadServices().contains(destroyed_ptr),
        false, "destroying disabled service removes deferred load entry");
  }

  std::printf("spellcheck dictionary: %d checks, %d failures\n", checks,
              failures);
  return failures == 0 ? 0 : 1;
}
