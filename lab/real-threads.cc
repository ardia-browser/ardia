#include <windows.h>
#include <tlhelp32.h>
#include <cstdio>
#include "ardia/win/shutdown_threads.h"
static DWORD WINAPI Hold(void* background) {
  if (background) SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN);
  Sleep(INFINITE);
  return 0;
}
static LONG Base(DWORD id) {
  HANDLE s = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
  THREADENTRY32 e = {}; e.dwSize = sizeof(e); LONG found = -1;
  for (BOOL m = Thread32First(s, &e); m; m = Thread32Next(s, &e)) if (e.th32ThreadID == id) found = e.tpBasePri;
  CloseHandle(s);
  return found;
}
int main() {
  int bad = 0;
  struct { const char* name; DWORD cls; LONG normal; } classes[] = {{"idle", IDLE_PRIORITY_CLASS, 4}, {"below", BELOW_NORMAL_PRIORITY_CLASS, 6}, {"normal", NORMAL_PRIORITY_CLASS, 8}, {"above", ABOVE_NORMAL_PRIORITY_CLASS, 10}, {"high", HIGH_PRIORITY_CLASS, 13}};
  for (auto& c : classes) {
    SetPriorityClass(GetCurrentProcess(), c.cls);
    DWORD ids[5]; HANDLE h[5]; int prio[5] = {THREAD_PRIORITY_LOWEST, THREAD_PRIORITY_BELOW_NORMAL, THREAD_PRIORITY_NORMAL, THREAD_PRIORITY_ABOVE_NORMAL, 0};
    for (int i = 0; i < 5; i++) { h[i] = CreateThread(nullptr, 0, Hold, i == 4 ? (void*)1 : nullptr, 0, &ids[i]); if (i < 4) SetThreadPriority(h[i], prio[i]); }
    Sleep(200);
    LONG before[5], after[5]; for (int i = 0; i < 5; i++) before[i] = Base(ids[i]);
    ardia_win::RaiseLowThreadsForShutdown();
    for (int i = 0; i < 5; i++) after[i] = Base(ids[i]);
    printf("REAL %s class=%lu", c.name, GetPriorityClass(GetCurrentProcess()));
    for (int i = 0; i < 5; i++) { LONG want = before[i] < c.normal ? c.normal : before[i]; bool ok = after[i] == want; bad += !ok; printf(" %ld->%ld%s", before[i], after[i], ok ? "" : "(WRONG)"); }
    printf("\n");
    for (int i = 0; i < 5; i++) { TerminateThread(h[i], 0); CloseHandle(h[i]); }
  }
  SetPriorityClass(GetCurrentProcess(), NORMAL_PRIORITY_CLASS);
  printf("REAL wrong %d\n", bad);
  return bad;
}
