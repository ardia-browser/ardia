// Copyright 2026 Ardia. Apache-2.0.

#include "chrome/browser/ardia/ac_tab_history_files.h"

#include <map>
#include <optional>
#include <string>
#include <utility>

#include "base/files/file.h"
#include "base/files/file_enumerator.h"
#include "base/files/file_util.h"
#include "base/functional/bind.h"
#include "base/functional/callback.h"
#include "base/functional/callback_helpers.h"
#include "base/json/json_reader.h"
#include "base/no_destructor.h"
#include "base/rand_util.h"
#include "base/strings/string_number_conversions.h"
#include "base/strings/string_util.h"
#include "base/task/thread_pool.h"
#include "base/values.h"

namespace ardia {

namespace {

constexpr char kTabHistoryDir[] = "Ardia Tab History";
constexpr char kTabHistoryCleared[] = "Ardia Tab History Cleared";
constexpr char kTabHistoryUncleared[] = "Ardia Tab History Uncleared";

struct KnownTabHistory {
  std::string generation;
  bool marked = false;
};

std::map<base::FilePath, KnownTabHistory>& KnownTabHistories() {
  static base::NoDestructor<std::map<base::FilePath, KnownTabHistory>> known;
  return *known;
}

KnownTabHistory* LatestTabHistory(const base::FilePath& dir,
                                  const std::string& generation) {
  auto known = KnownTabHistories().find(dir);
  return known != KnownTabHistories().end() &&
                 known->second.generation == generation
             ? &known->second
             : nullptr;
}

struct SavedClear {
  bool finished() const { return note.empty() || note == marker; }
  std::string marker;
  std::string note;
};

bool IsMissing(const base::FilePath& path) {
  return base::File(path, base::File::FLAG_OPEN | base::File::FLAG_READ)
             .error_details() == base::File::FILE_ERROR_NOT_FOUND;
}

std::optional<std::string> ReadTabHistoryFile(const base::FilePath& path) {
  std::string generation;
  if (!base::ReadFileToStringWithMaxSize(path, &generation, 64) &&
      !IsMissing(path)) {
    return std::nullopt;
  }
  return std::string(base::TrimWhitespaceASCII(generation, base::TRIM_ALL));
}

std::optional<SavedClear> ReadSavedClear(TabHistoryPaths paths) {
  std::optional<std::string> marker = ReadTabHistoryFile(paths.marker);
  std::optional<std::string> note = ReadTabHistoryFile(paths.note);
  if (!marker || !note) {
    return std::nullopt;
  }
  return SavedClear{std::move(*marker), std::move(*note)};
}

bool ReplaceTabHistoryFile(const base::FilePath& path,
                           const std::string& data) {
  const base::FilePath temp = path.AddExtensionASCII("new");
  if (!base::WriteFile(temp, data)) {
    return false;
  }
  if (!base::ReplaceFile(temp, path, nullptr)) {
    base::DeleteFile(temp);
    return false;
  }
  return true;
}

bool IsTabHistoryFrom(const std::string& data, const std::string& generation) {
  std::optional<base::DictValue> saved =
      base::JSONReader::ReadDict(data, base::JSON_PARSE_RFC);
  const std::string* written = saved ? saved->FindString("generation") : nullptr;
  return written && *written == generation;
}

struct ClearProgress {
  bool marked = false;
  bool finished = false;
};

ClearProgress ClearTabHistoryFiles(TabHistoryPaths paths,
                                   KnownTabHistory clear) {
  if (IsMissing(paths.profile)) {
    return {true, true};
  }
  bool deleted = true;
  if (!clear.marked) {
    const bool noted = ReplaceTabHistoryFile(paths.note, clear.generation);
    deleted = ReplaceTabHistoryFile(paths.marker, clear.generation) && noted;
  }
  const bool marked = deleted;
  base::FileEnumerator files(paths.files, false, base::FileEnumerator::FILES,
                             base::FilePath::StringType(),
                             base::FileEnumerator::FolderSearchPolicy::MATCH_ONLY,
                             base::FileEnumerator::ErrorPolicy::STOP_ENUMERATION);
  for (base::FilePath path = files.Next(); !path.empty(); path = files.Next()) {
    std::string data;
    if (clear.marked && !base::ReadFileToString(path, &data)) {
      deleted = false;
    } else if (!clear.marked || !IsTabHistoryFrom(data, clear.generation)) {
      deleted = base::DeleteFile(path) && deleted;
    }
  }
  const base::File::Error error = files.GetError();
  return {marked, deleted &&
                      (error == base::File::FILE_OK ||
                       error == base::File::FILE_ERROR_NOT_FOUND) &&
                      base::DeleteFile(paths.note)};
}

void AfterTabHistoryWait(base::TimeDelta wait,
                         base::OnceCallback<void(base::TimeDelta)> then) {
  const base::TimeDelta next = wait.is_positive() ? 2 * wait : base::Minutes(1);
  base::SequencedTaskRunner::GetCurrentDefault()->PostDelayedTask(
      FROM_HERE, base::BindOnce(std::move(then), next), next);
}

void FinishClearingTabHistory(base::FilePath dir,
                              std::string generation,
                              base::TimeDelta wait) {
  const KnownTabHistory* clear = LatestTabHistory(dir, generation);
  if (!clear) {
    return;
  }
  TabHistoryFiles()->PostTaskAndReplyWithResult(
      FROM_HERE,
      base::BindOnce(&ClearTabHistoryFiles, TabHistoryPaths(dir), *clear),
      base::BindOnce(
          [](base::FilePath dir, std::string generation, base::TimeDelta wait,
             ClearProgress progress) {
            if (KnownTabHistory* clear = LatestTabHistory(dir, generation)) {
              clear->marked = progress.marked;
            }
            if (!progress.finished) {
              AfterTabHistoryWait(wait, base::BindOnce(&FinishClearingTabHistory,
                                                       dir, generation));
            }
          },
          dir, generation, wait));
}

}

TabHistoryPaths::TabHistoryPaths(const base::FilePath& profile)
    : profile(profile),
      files(profile.AppendASCII(kTabHistoryDir)),
      marker(profile.AppendASCII(kTabHistoryCleared)),
      note(profile.AppendASCII(kTabHistoryUncleared)) {}

scoped_refptr<base::SequencedTaskRunner> TabHistoryFiles() {
  static base::NoDestructor<scoped_refptr<base::SequencedTaskRunner>> runner(
      base::ThreadPool::CreateSequencedTaskRunner(
          {base::MayBlock(), base::TaskPriority::USER_VISIBLE,
           base::TaskShutdownBehavior::BLOCK_SHUTDOWN}));
  return *runner;
}

bool WriteTabHistory(base::FilePath path, std::string data) {
  return base::CreateDirectory(path.DirName()) &&
         ReplaceTabHistoryFile(path, data);
}

std::optional<std::string> TabHistoryGeneration(const base::FilePath& dir) {
  auto known = KnownTabHistories().find(dir);
  return known != KnownTabHistories().end() && known->second.marked
             ? std::optional<std::string>(known->second.generation)
             : std::nullopt;
}

void AskTabHistoryGeneration(
    base::FilePath dir,
    base::OnceCallback<void(std::optional<std::string>)> then) {
  if (std::optional<std::string> generation = TabHistoryGeneration(dir)) {
    return std::move(then).Run(std::move(generation));
  }
  LoadTabHistoryGeneration(dir, base::TimeDelta());
  TabHistoryFiles()->PostTaskAndReply(
      FROM_HERE, base::DoNothing(),
      base::BindOnce(
          [](base::FilePath dir,
             base::OnceCallback<void(std::optional<std::string>)> then) {
            std::move(then).Run(TabHistoryGeneration(dir));
          },
          dir, std::move(then)));
}

void ClearTabHistory(base::FilePath dir) {
  const std::string generation = base::NumberToString(base::RandUint64());
  KnownTabHistories()[dir] = {generation, false};
  FinishClearingTabHistory(dir, generation, base::TimeDelta());
}

void LoadTabHistoryGeneration(base::FilePath dir, base::TimeDelta wait) {
  if (KnownTabHistories().contains(dir)) {
    return;
  }
  TabHistoryFiles()->PostTaskAndReplyWithResult(
      FROM_HERE, base::BindOnce(&ReadSavedClear, TabHistoryPaths(dir)),
      base::BindOnce(
          [](base::FilePath dir, base::TimeDelta wait,
             std::optional<SavedClear> saved) {
            if (KnownTabHistories().contains(dir)) {
              return;
            }
            if (!saved) {
              return AfterTabHistoryWait(
                  wait, base::BindOnce(&LoadTabHistoryGeneration, dir));
            }
            if (!saved->finished()) {
              return ClearTabHistory(dir);
            }
            KnownTabHistories()[dir] = {saved->marker, true};
            if (!saved->note.empty()) {
              FinishClearingTabHistory(dir, saved->marker, base::TimeDelta());
            }
          },
          dir, wait));
}

}
