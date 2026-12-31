#pragma once
struct AddTabTypes { static constexpr int ADD_NONE = 0; static constexpr int ADD_ACTIVE = 1; };
enum class TabMutedReason { kNone, kExtension, kAudioIndicator, kContentSetting, kContentSettingChrome };
