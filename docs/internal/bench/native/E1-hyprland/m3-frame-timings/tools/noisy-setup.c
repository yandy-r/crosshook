/* noisy-setup.exe: a stand-in Windows installer for YAN-3039. It writes installer-shaped
   Wine debug lines through ntdll's __wine_dbg_output (the path Wine's own fixme/err lines
   take to the unix stderr that CrossHook streams; a console app's stdout does not reach it
   under Proton), like a chatty Wine installer: 50 batches of 200 lines
   20 ms apart, one 5,000-line burst, then 100 batches of 100 lines 10 ms apart
   (25,000 lines), and exits 0. Mirrors the YAN-905 headless gate's shape. */
#include <stdio.h>
#include <windows.h>
typedef int (__cdecl *dbg_output_fn)(const char *);
static dbg_output_fn dbg_output;
static int n = 0;
static void emit(const char *text) {
    if (dbg_output) dbg_output(text); else { fputs(text, stdout); fflush(stdout); }
}
static void lines(int count) {
    char buf[160];
    for (int i = 0; i < count; i++, n++) {
        snprintf(buf, sizeof buf, "0024:fixme:ver:GetCurrentPackageId (%05d) stub, installing data%d.cab\n", n, n);
        emit(buf);
    }
}
int main(void) {
    dbg_output = (dbg_output_fn)GetProcAddress(GetModuleHandleA("ntdll.dll"), "__wine_dbg_output");
    for (int b = 0; b < 50; b++) { lines(200); Sleep(20); }
    lines(5000);
    for (int b = 0; b < 100; b++) { lines(100); Sleep(10); }
    char done[64];
    snprintf(done, sizeof done, "Setup completed: %d lines\n", n);
    emit(done);
    return 0;
}
