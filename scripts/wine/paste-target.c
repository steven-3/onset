#ifndef UNICODE
#define UNICODE
#endif
#ifndef _UNICODE
#define _UNICODE
#endif
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define WM_TARGET_STATUS    (WM_APP + 1)
#define WM_TARGET_CLEAR     (WM_APP + 2)
#define WM_TARGET_FOCUS     (WM_APP + 3)
#define WM_TARGET_SEED_CLIP (WM_APP + 4)
#define WM_TARGET_READ_CLIP (WM_APP + 5)

static HWND g_main_hwnd = NULL;
static HWND g_edit_hwnd = NULL;
static HFONT g_font = NULL;
static int g_clearing = 0;

static void write_hex_utf8_from_wide(const wchar_t *wstr, int wlen) {
    if (!wstr || wlen <= 0) {
        return;
    }
    int need = WideCharToMultiByte(CP_UTF8, 0, wstr, wlen, NULL, 0, NULL, NULL);
    if (need <= 0) {
        return;
    }
    unsigned char *buf = (unsigned char *)malloc((size_t)need);
    if (!buf) {
        return;
    }
    int n = WideCharToMultiByte(CP_UTF8, 0, wstr, wlen, (char *)buf, need, NULL, NULL);
    for (int i = 0; i < n; ++i) {
        fprintf(stdout, "%02x", (unsigned int)buf[i]);
    }
    free(buf);
}

static wchar_t *read_edit_wide(int *out_len) {
    *out_len = 0;
    if (!g_edit_hwnd) {
        return NULL;
    }
    int len = GetWindowTextLengthW(g_edit_hwnd);
    if (len <= 0) {
        return NULL;
    }
    wchar_t *buf = (wchar_t *)malloc(((size_t)len + 1) * sizeof(wchar_t));
    if (!buf) {
        return NULL;
    }
    int copied = GetWindowTextW(g_edit_hwnd, buf, len + 1);
    if (copied < 0) {
        free(buf);
        return NULL;
    }
    buf[copied] = L'\0';
    *out_len = copied;
    return buf;
}

static int hex_val(char c) {
    if (c >= '0' && c <= '9') return c - '0';
    if (c >= 'a' && c <= 'f') return 10 + (c - 'a');
    if (c >= 'A' && c <= 'F') return 10 + (c - 'A');
    return -1;
}

static wchar_t *decode_hex_utf8_to_wide(const char *hex) {
    size_t hlen = strlen(hex);
    while (hlen > 0 && (hex[hlen - 1] == '\r' || hex[hlen - 1] == '\n' || hex[hlen - 1] == ' ')) {
        --hlen;
    }
    size_t blen = hlen / 2;
    unsigned char *bytes = (unsigned char *)malloc(blen + 1);
    if (!bytes) {
        return NULL;
    }
    for (size_t i = 0; i < blen; ++i) {
        int hi = hex_val(hex[2 * i]);
        int lo = hex_val(hex[2 * i + 1]);
        if (hi < 0 || lo < 0) {
            free(bytes);
            return NULL;
        }
        bytes[i] = (unsigned char)((hi << 4) | lo);
    }
    bytes[blen] = 0;
    int wneed = MultiByteToWideChar(CP_UTF8, 0, (const char *)bytes, (int)blen, NULL, 0);
    wchar_t *wbuf = (wchar_t *)malloc(((size_t)wneed + 1) * sizeof(wchar_t));
    if (!wbuf) {
        free(bytes);
        return NULL;
    }
    if (wneed > 0) {
        MultiByteToWideChar(CP_UTF8, 0, (const char *)bytes, (int)blen, wbuf, wneed);
    }
    wbuf[wneed] = L'\0';
    free(bytes);
    return wbuf;
}

static void emit_status(const char *tag) {
    HWND fg = GetForegroundWindow();
    HWND focus = GetFocus();
    int wlen = 0;
    wchar_t *text = read_edit_wide(&wlen);
    fprintf(
        stdout,
        "%s fg=0x%llx is_fg=%d focus=0x%llx is_edit_focus=%d wlen=%d text_hex=",
        tag,
        (unsigned long long)(uintptr_t)fg,
        fg == g_main_hwnd ? 1 : 0,
        (unsigned long long)(uintptr_t)focus,
        focus == g_edit_hwnd ? 1 : 0,
        wlen
    );
    write_hex_utf8_from_wide(text, wlen);
    fprintf(stdout, "\n");
    fflush(stdout);
    free(text);
}

static void handle_seed_clip(wchar_t *wtext) {
    int ok = 0;
    DWORD err = 0;
    for (int attempt = 0; attempt < 20; ++attempt) {
        if (OpenClipboard(g_main_hwnd)) {
            if (EmptyClipboard()) {
                size_t chars = wcslen(wtext) + 1;
                HGLOBAL hmem = GlobalAlloc(GMEM_MOVEABLE, chars * sizeof(wchar_t));
                if (hmem) {
                    void *dst = GlobalLock(hmem);
                    if (dst) {
                        memcpy(dst, wtext, chars * sizeof(wchar_t));
                        GlobalUnlock(hmem);
                        if (SetClipboardData(CF_UNICODETEXT, hmem) != NULL) {
                            ok = 1;
                        } else {
                            err = GetLastError();
                            GlobalFree(hmem);
                        }
                    } else {
                        err = GetLastError();
                        GlobalFree(hmem);
                    }
                } else {
                    err = GetLastError();
                }
            } else {
                err = GetLastError();
            }
            CloseClipboard();
            break;
        }
        err = GetLastError();
        Sleep(10);
    }
    DWORD seq = GetClipboardSequenceNumber();
    fprintf(stdout, "CLIP_SET ok=%d seq=%lu err=%lu\n", ok, (unsigned long)seq, (unsigned long)err);
    fflush(stdout);
    free(wtext);
}

static void handle_read_clip(void) {
    int ok = 0;
    DWORD err = 0;
    DWORD seq = GetClipboardSequenceNumber();
    wchar_t *copy = NULL;
    int copy_len = 0;
    for (int attempt = 0; attempt < 20; ++attempt) {
        if (OpenClipboard(g_main_hwnd)) {
            HANDLE h = GetClipboardData(CF_UNICODETEXT);
            if (h) {
                const wchar_t *src = (const wchar_t *)GlobalLock(h);
                if (src) {
                    copy_len = (int)wcslen(src);
                    copy = (wchar_t *)malloc(((size_t)copy_len + 1) * sizeof(wchar_t));
                    if (copy) {
                        memcpy(copy, src, ((size_t)copy_len + 1) * sizeof(wchar_t));
                        ok = 1;
                    }
                    GlobalUnlock(h);
                }
            } else {
                ok = 1;
            }
            CloseClipboard();
            break;
        }
        err = GetLastError();
        Sleep(10);
    }
    fprintf(stdout, "CLIP ok=%d seq=%lu err=%lu text_hex=", ok, (unsigned long)seq, (unsigned long)err);
    write_hex_utf8_from_wide(copy, copy_len);
    fprintf(stdout, "\n");
    fflush(stdout);
    free(copy);
}

static LRESULT CALLBACK target_wnd_proc(HWND hwnd, UINT msg, WPARAM wparam, LPARAM lparam) {
    switch (msg) {
    case WM_SIZE:
        if (g_edit_hwnd) {
            RECT rc;
            GetClientRect(hwnd, &rc);
            MoveWindow(g_edit_hwnd, 16, 16, rc.right - 32, rc.bottom - 32, TRUE);
        }
        return 0;
    case WM_SETFOCUS:
        if (g_edit_hwnd) {
            SetFocus(g_edit_hwnd);
        }
        return 0;
    case WM_COMMAND:
        if (HIWORD(wparam) == EN_CHANGE && !g_clearing && (HWND)lparam == g_edit_hwnd) {
            int wlen = 0;
            wchar_t *text = read_edit_wide(&wlen);
            if (wlen > 0) {
                fprintf(
                    stdout,
                    "CHANGED tick=%llu wlen=%d text_hex=",
                    (unsigned long long)GetTickCount64(),
                    wlen
                );
                write_hex_utf8_from_wide(text, wlen);
                fprintf(stdout, "\n");
                fflush(stdout);
            }
            free(text);
        }
        return 0;
    case WM_TARGET_STATUS:
        emit_status("STATUS");
        return 0;
    case WM_TARGET_CLEAR:
        g_clearing = 1;
        if (g_edit_hwnd) {
            SetWindowTextW(g_edit_hwnd, L"");
            SetFocus(g_edit_hwnd);
        }
        g_clearing = 0;
        emit_status("CLEARED");
        return 0;
    case WM_TARGET_FOCUS:
    {
        /* A click would do this. A window may only take the front when it shares the input of the
         * one that has it. */
        DWORD front = GetWindowThreadProcessId(GetForegroundWindow(), NULL);
        BOOL shared = front != 0 && front != GetCurrentThreadId()
            && AttachThreadInput(GetCurrentThreadId(), front, TRUE);
        BringWindowToTop(hwnd);
        SetForegroundWindow(hwnd);
        if (g_edit_hwnd) {
            SetFocus(g_edit_hwnd);
        }
        if (shared) {
            AttachThreadInput(GetCurrentThreadId(), front, FALSE);
        }
        emit_status("FOCUSED");
    }
        return 0;
    case WM_TARGET_SEED_CLIP:
        handle_seed_clip((wchar_t *)lparam);
        return 0;
    case WM_TARGET_READ_CLIP:
        handle_read_clip();
        return 0;
    case WM_CLOSE:
        DestroyWindow(hwnd);
        return 0;
    case WM_DESTROY:
        PostQuitMessage(0);
        return 0;
    default:
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
}

static DWORD WINAPI stdin_reader_thread(LPVOID param) {
    (void)param;
    char line[4096];
    while (fgets(line, sizeof(line), stdin) != NULL) {
        size_t len = strlen(line);
        while (len > 0 && (line[len - 1] == '\r' || line[len - 1] == '\n')) {
            line[--len] = '\0';
        }
        if (strcmp(line, "STATUS") == 0) {
            PostMessageW(g_main_hwnd, WM_TARGET_STATUS, 0, 0);
        } else if (strcmp(line, "CLEAR") == 0) {
            PostMessageW(g_main_hwnd, WM_TARGET_CLEAR, 0, 0);
        } else if (strcmp(line, "FOCUS") == 0) {
            PostMessageW(g_main_hwnd, WM_TARGET_FOCUS, 0, 0);
        } else if (strncmp(line, "SEED_CLIP ", 10) == 0) {
            wchar_t *wtext = decode_hex_utf8_to_wide(line + 10);
            if (wtext) {
                if (!PostMessageW(g_main_hwnd, WM_TARGET_SEED_CLIP, 0, (LPARAM)wtext)) {
                    free(wtext);
                }
            } else {
                fprintf(stdout, "CLIP_SET ok=0 seq=0 err=87\n");
                fflush(stdout);
            }
        } else if (strcmp(line, "READ_CLIP") == 0) {
            PostMessageW(g_main_hwnd, WM_TARGET_READ_CLIP, 0, 0);
        } else if (strcmp(line, "QUIT") == 0) {
            PostMessageW(g_main_hwnd, WM_CLOSE, 0, 0);
            return 0;
        }
    }
    PostMessageW(g_main_hwnd, WM_CLOSE, 0, 0);
    return 0;
}

/*
 * Test-only Windows paste target for Step 6c (Onset.exe end-to-end dictation).
 * Creates a focused window with a multiline EDIT control and speaks a simple
 * line-based stdin/stdout protocol so the test runner can assert focus, seed/read
 * the clipboard, clear text, and capture exact pasted text and arrival timing.
 */
int wmain(void) {
    HINSTANCE hinst = GetModuleHandleW(NULL);
    WNDCLASSW wc;
    ZeroMemory(&wc, sizeof(wc));
    wc.lpfnWndProc = target_wnd_proc;
    wc.hInstance = hinst;
    wc.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1);
    wc.hCursor = LoadCursorW(NULL, IDC_IBEAM);
    wc.lpszClassName = L"OnsetWinePasteTarget";

    if (!RegisterClassW(&wc)) {
        fprintf(stderr, "RegisterClassW failed: %lu\n", (unsigned long)GetLastError());
        return 1;
    }

    g_main_hwnd = CreateWindowExW(
        0,
        wc.lpszClassName,
        L"Onset Dictation Target",
        WS_OVERLAPPEDWINDOW | WS_VISIBLE,
        220,
        120,
        840,
        280,
        NULL,
        NULL,
        hinst,
        NULL
    );
    if (!g_main_hwnd) {
        fprintf(stderr, "CreateWindowExW failed: %lu\n", (unsigned long)GetLastError());
        return 1;
    }

    g_edit_hwnd = CreateWindowExW(
        WS_EX_CLIENTEDGE,
        L"EDIT",
        L"",
        WS_CHILD | WS_VISIBLE | WS_VSCROLL | ES_MULTILINE | ES_AUTOVSCROLL,
        16,
        16,
        792,
        208,
        g_main_hwnd,
        NULL,
        hinst,
        NULL
    );
    if (!g_edit_hwnd) {
        fprintf(stderr, "CreateWindowExW(EDIT) failed: %lu\n", (unsigned long)GetLastError());
        return 1;
    }

    g_font = CreateFontW(
        -22, 0, 0, 0, FW_NORMAL, FALSE, FALSE, FALSE,
        DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS,
        CLEARTYPE_QUALITY, DEFAULT_PITCH | FF_SWISS, L"Tahoma"
    );
    if (g_font) {
        SendMessageW(g_edit_hwnd, WM_SETFONT, (WPARAM)g_font, TRUE);
    }

    ShowWindow(g_main_hwnd, SW_SHOW);
    UpdateWindow(g_main_hwnd);

    ULONGLONG deadline = GetTickCount64() + 3000;
    int focused = 0;
    MSG msg;
    while (GetTickCount64() < deadline) {
        SetForegroundWindow(g_main_hwnd);
        SetFocus(g_edit_hwnd);
        while (PeekMessageW(&msg, NULL, 0, 0, PM_REMOVE)) {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        if (GetForegroundWindow() == g_main_hwnd && GetFocus() == g_edit_hwnd) {
            focused = 1;
            break;
        }
        Sleep(15);
    }

    if (!focused) {
        fprintf(
            stdout,
            "FOCUS_FAILED fg=0x%llx focus=0x%llx\n",
            (unsigned long long)(uintptr_t)GetForegroundWindow(),
            (unsigned long long)(uintptr_t)GetFocus()
        );
        fflush(stdout);
        DestroyWindow(g_main_hwnd);
        return 2;
    }

    HANDLE reader = CreateThread(NULL, 0, stdin_reader_thread, NULL, 0, NULL);
    if (!reader) {
        fprintf(stderr, "CreateThread failed: %lu\n", (unsigned long)GetLastError());
        DestroyWindow(g_main_hwnd);
        return 1;
    }

    fprintf(
        stdout,
        "READY pid=%lu hwnd=0x%llx edit=0x%llx\n",
        (unsigned long)GetCurrentProcessId(),
        (unsigned long long)(uintptr_t)g_main_hwnd,
        (unsigned long long)(uintptr_t)g_edit_hwnd
    );
    fflush(stdout);

    while (GetMessageW(&msg, NULL, 0, 0) > 0) {
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }

    WaitForSingleObject(reader, 500);
    CloseHandle(reader);
    if (g_font) {
        DeleteObject(g_font);
    }
    return 0;
}
