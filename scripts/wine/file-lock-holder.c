#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>

static int has_matching_file(const wchar_t *pattern) {
    WIN32_FIND_DATAW fd;
    HANDLE fh = FindFirstFileW(pattern, &fd);
    if (fh == INVALID_HANDLE_VALUE) {
        return 0;
    }
    FindClose(fh);
    return 1;
}

/*
 * Test-only Windows helper for Step 3 (file locking).
 *
 * Opens <path> for reading WITHOUT FILE_SHARE_DELETE so rename-over-target
 * encounters a sharing/access violation (os error 5 / 32). Writes <ready_file>,
 * polls for <tmp_glob> (inflect's sibling temp file), holds for
 * <hold_after_tmp_ms> after <tmp_glob> appears, then closes the handle.
 */
int wmain(int argc, wchar_t **argv) {
    if (argc < 5) {
        fwprintf(stderr,
                 L"usage: file-lock-holder.exe <path> <tmp_glob> <hold_after_tmp_ms> <max_wait_ms> [ready_file]\n");
        return 2;
    }
    const wchar_t *path = argv[1];
    const wchar_t *tmp_glob = argv[2];
    unsigned long hold_after_tmp_ms = wcstoul(argv[3], NULL, 10);
    unsigned long max_wait_ms = wcstoul(argv[4], NULL, 10);
    const wchar_t *ready_file = argc >= 6 ? argv[5] : NULL;

    HANDLE h = CreateFileW(
        path,
        GENERIC_READ,
        FILE_SHARE_READ | FILE_SHARE_WRITE,
        NULL,
        OPEN_EXISTING,
        FILE_ATTRIBUTE_NORMAL,
        NULL
    );
    if (h == INVALID_HANDLE_VALUE) {
        fwprintf(stderr, L"CreateFileW failed: %lu\n", GetLastError());
        return 1;
    }

    if (ready_file && ready_file[0] != L'\0') {
        HANDLE rf = CreateFileW(
            ready_file,
            GENERIC_WRITE,
            FILE_SHARE_READ,
            NULL,
            CREATE_ALWAYS,
            FILE_ATTRIBUTE_NORMAL,
            NULL
        );
        if (rf != INVALID_HANDLE_VALUE) {
            DWORD written = 0;
            WriteFile(rf, "LOCKED\n", 7, &written, NULL);
            CloseHandle(rf);
        }
    }
    fprintf(stdout, "LOCKED\n");
    fflush(stdout);

    ULONGLONG start = GetTickCount64();
    int saw_tmp = 0;
    while (GetTickCount64() - start < max_wait_ms) {
        if (has_matching_file(tmp_glob)) {
            saw_tmp = 1;
            break;
        }
        Sleep(5);
    }

    if (saw_tmp) {
        ULONGLONG t_tmp = GetTickCount64();
        fprintf(stdout, "SAW_TMP at_ms=%llu\n", (unsigned long long)(t_tmp - start));
        fflush(stdout);
        Sleep(hold_after_tmp_ms);
        ULONGLONG t_rel = GetTickCount64();
        CloseHandle(h);
        fprintf(stdout, "RELEASED held_ms=%llu\n", (unsigned long long)(t_rel - t_tmp));
        fflush(stdout);
        return 0;
    }

    CloseHandle(h);
    fprintf(stdout, "TIMEOUT_NO_TMP waited_ms=%llu\n", (unsigned long long)(GetTickCount64() - start));
    fflush(stdout);
    return 3;
}
