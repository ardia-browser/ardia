#include <CoreServices/CoreServices.h>
#include <sys/stat.h>
#include <stdio.h>
#include <unistd.h>
#include <fcntl.h>
static long batches, dropped, same; static struct timespec last; static off_t size; static int hold = 0;
static void cb(ConstFSEventStreamRef s, void *i, size_t n, void *p, const FSEventStreamEventFlags *f, const FSEventStreamEventId *d) {
  char **paths = p; batches++;
  for (size_t k = 0; k < n; k++) if (f[k] & 1) {
    struct stat st; int ok = stat(paths[k], &st) == 0; dropped++;
    int old = ok && dropped > 1 && st.st_mtimespec.tv_sec == last.tv_sec && st.st_mtimespec.tv_nsec == last.tv_nsec && st.st_size == size;
    same += old; last = st.st_mtimespec; size = st.st_size;
    if (dropped <= 6) printf("row: dropped batch %ld: flags 0x%x, path %s, %zu events in the batch, folder looks the same as last time: %s\n", dropped, f[k], paths[k], n, old ? "yes" : "no");
  }
  if (hold) usleep(300000);
}
int main(int c, char **v) {
  hold = 1; CFStringRef path = CFStringCreateWithCString(0, v[1], kCFStringEncodingUTF8); CFArrayRef a = CFArrayCreate(0, (const void **)&path, 1, &kCFTypeArrayCallBacks);
  FSEventStreamRef s = FSEventStreamCreate(0, cb, 0, a, kFSEventStreamEventIdSinceNow, 0.05, 0x02 | 0x04 | 0x10);
  FSEventStreamSetDispatchQueue(s, dispatch_queue_create("probe", 0)); FSEventStreamStart(s); sleep(1);
  char name[1200]; long made = 0; time_t end = time(0) + 40;
  for (int d = 0; d < 50; d++) { snprintf(name, sizeof name, "%s/deep/%d", v[1], d); mkdir(name, 0755); }
  while (time(0) < end) for (int k = 0; k < 2000; k++) { snprintf(name, sizeof name, "%s/deep/%ld/%ld.nns", v[1], made % 50, made % 100000); int h = open(name, O_CREAT | O_WRONLY | O_TRUNC, 0644); if (h >= 0) { write(h, "x", 1); close(h); } made++; }
  hold = 0; sleep(5); FSEventStreamStop(s);
  printf("row: %ld files written, %ld batches, %ld reports with the flag, %ld of them for a folder that looks the same as at the last such report\n", made, batches, dropped, same); return 0;
}
