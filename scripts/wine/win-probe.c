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

typedef struct {
    wchar_t class_name[256];
    DWORD filter_pid;
    int min_w;
    int min_h;
    int visible_only;
    int print_matches;
    int post_close;
    int post_tray_open;
    HWND first_visible;
    int count;
    int visible_count;
} EnumCtx;

static void write_hex_utf8(const wchar_t *wstr) {
    if (!wstr || !wstr[0]) {
        return;
    }
    int wlen = (int)wcslen(wstr);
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

static void print_fg_line(void) {
    HWND fg = GetForegroundWindow();
    DWORD pid = 0;
    DWORD tid = fg ? GetWindowThreadProcessId(fg, &pid) : 0;
    wchar_t fg_cls[256] = {0};
    if (fg) {
        GetClassNameW(fg, fg_cls, 256);
    }
    HWND focus = NULL;
    wchar_t focus_cls[256] = {0};
    if (tid != 0) {
        GUITHREADINFO gui;
        ZeroMemory(&gui, sizeof(gui));
        gui.cbSize = sizeof(gui);
        if (GetGUIThreadInfo(tid, &gui)) {
            focus = gui.hwndFocus;
            if (focus) {
                GetClassNameW(focus, focus_cls, 256);
            }
        }
    }
    fprintf(
        stdout,
        "FG hwnd=0x%llx pid=%lu focus=0x%llx class_hex=",
        (unsigned long long)(uintptr_t)fg,
        (unsigned long)pid,
        (unsigned long long)(uintptr_t)focus
    );
    write_hex_utf8(fg_cls);
    fprintf(stdout, " focus_class_hex=");
    write_hex_utf8(focus_cls);
    fprintf(stdout, "\n");
}

static BOOL CALLBACK enum_windows_cb(HWND hwnd, LPARAM lparam) {
    EnumCtx *ctx = (EnumCtx *)lparam;
    wchar_t cls[256] = {0};
    if (GetClassNameW(hwnd, cls, 256) <= 0) {
        return TRUE;
    }
    if (wcscmp(cls, ctx->class_name) != 0) {
        return TRUE;
    }

    DWORD pid = 0;
    GetWindowThreadProcessId(hwnd, &pid);
    if (ctx->filter_pid != 0 && pid != ctx->filter_pid) {
        return TRUE;
    }

    int visible = IsWindowVisible(hwnd) ? 1 : 0;
    RECT rc;
    ZeroMemory(&rc, sizeof(rc));
    GetWindowRect(hwnd, &rc);
    int w = rc.right - rc.left;
    int h = rc.bottom - rc.top;

    if (ctx->visible_only && (!visible || w < ctx->min_w || h < ctx->min_h)) {
        return TRUE;
    }

    ctx->count += 1;
    if (visible && w >= ctx->min_w && h >= ctx->min_h) {
        ctx->visible_count += 1;
        if (!ctx->first_visible) {
            ctx->first_visible = hwnd;
        }
    }

    if (ctx->print_matches) {
        HWND owner = GetWindow(hwnd, GW_OWNER);
        LONG_PTR exstyle = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        wchar_t title[256] = {0};
        GetWindowTextW(hwnd, title, 256);
        fprintf(
            stdout,
            "WIN hwnd=0x%llx pid=%lu visible=%d owner=0x%llx rect=%ld,%ld,%ld,%ld w=%d h=%d exstyle=0x%llx title_hex=",
            (unsigned long long)(uintptr_t)hwnd,
            (unsigned long)pid,
            visible,
            (unsigned long long)(uintptr_t)owner,
            (long)rc.left,
            (long)rc.top,
            (long)rc.right,
            (long)rc.bottom,
            w,
            h,
            (unsigned long long)(uintptr_t)exstyle
        );
        write_hex_utf8(title);
        fprintf(stdout, "\n");
    }

    if (ctx->post_close) {
        BOOL ok = PostMessageW(hwnd, WM_CLOSE, 0, 0);
        DWORD err = ok ? 0 : GetLastError();
        fprintf(
            stdout,
            "CLOSED hwnd=0x%llx pid=%lu ok=%d err=%lu\n",
            (unsigned long long)(uintptr_t)hwnd,
            (unsigned long)pid,
            ok ? 1 : 0,
            (unsigned long)err
        );
    }

    if (ctx->post_tray_open) {
        /* What Explorer posts for a right click on Onset's icon under NOTIFYICON_VERSION_4:
           WM_TRAY_CALLBACK (WM_APP + 10), the event and the icon id in lParam, the point in
           wParam. */
        BOOL ok = PostMessageW(hwnd, WM_APP + 10, MAKEWPARAM(200, 200), MAKELPARAM(WM_CONTEXTMENU, 1));
        DWORD err = ok ? 0 : GetLastError();
        fprintf(
            stdout,
            "TRAY_OPENED hwnd=0x%llx pid=%lu ok=%d err=%lu\n",
            (unsigned long long)(uintptr_t)hwnd,
            (unsigned long)pid,
            ok ? 1 : 0,
            (unsigned long)err
        );
    }

    return TRUE;
}

static void utf8_to_wide(const char *src, wchar_t *dst, int dst_cap) {
    dst[0] = L'\0';
    if (!src || !src[0]) {
        return;
    }
    MultiByteToWideChar(CP_UTF8, 0, src, -1, dst, dst_cap);
    dst[dst_cap - 1] = L'\0';
}

static void cmd_list(const char *cls, DWORD filter_pid) {
    EnumCtx ctx;
    ZeroMemory(&ctx, sizeof(ctx));
    utf8_to_wide(cls, ctx.class_name, 256);
    ctx.filter_pid = filter_pid;
    ctx.print_matches = 1;
    EnumWindows(enum_windows_cb, (LPARAM)&ctx);
    print_fg_line();
    fprintf(stdout, "END count=%d visible=%d\n", ctx.count, ctx.visible_count);
    fflush(stdout);
}

static void cmd_wait_visible(const char *cls, DWORD filter_pid, int min_count, int min_w, int min_h, unsigned long timeout_ms) {
    ULONGLONG t0 = GetTickCount64();
    EnumCtx ctx;
    for (;;) {
        ZeroMemory(&ctx, sizeof(ctx));
        utf8_to_wide(cls, ctx.class_name, 256);
        ctx.filter_pid = filter_pid;
        ctx.min_w = min_w;
        ctx.min_h = min_h;
        EnumWindows(enum_windows_cb, (LPARAM)&ctx);
        if (ctx.visible_count >= min_count) {
            ULONGLONG elapsed = GetTickCount64() - t0;
            fprintf(stdout, "VISIBLE elapsed_ms=%llu tick=%llu\n",
                    (unsigned long long)elapsed, (unsigned long long)GetTickCount64());
            cmd_list(cls, filter_pid);
            return;
        }
        if (GetTickCount64() - t0 >= timeout_ms) {
            ULONGLONG elapsed = GetTickCount64() - t0;
            fprintf(stdout, "TIMEOUT elapsed_ms=%llu tick=%llu\n",
                    (unsigned long long)elapsed, (unsigned long long)GetTickCount64());
            cmd_list(cls, filter_pid);
            return;
        }
        Sleep(10);
    }
}

static void cmd_wait_hidden(const char *cls, DWORD filter_pid, unsigned long timeout_ms) {
    ULONGLONG t0 = GetTickCount64();
    EnumCtx ctx;
    for (;;) {
        ZeroMemory(&ctx, sizeof(ctx));
        utf8_to_wide(cls, ctx.class_name, 256);
        ctx.filter_pid = filter_pid;
        EnumWindows(enum_windows_cb, (LPARAM)&ctx);
        if (ctx.visible_count == 0) {
            ULONGLONG elapsed = GetTickCount64() - t0;
            fprintf(stdout, "HIDDEN elapsed_ms=%llu tick=%llu\n",
                    (unsigned long long)elapsed, (unsigned long long)GetTickCount64());
            cmd_list(cls, filter_pid);
            return;
        }
        if (GetTickCount64() - t0 >= timeout_ms) {
            ULONGLONG elapsed = GetTickCount64() - t0;
            fprintf(stdout, "TIMEOUT elapsed_ms=%llu tick=%llu\n",
                    (unsigned long long)elapsed, (unsigned long long)GetTickCount64());
            cmd_list(cls, filter_pid);
            return;
        }
        Sleep(20);
    }
}

static void cmd_close(const char *cls, DWORD filter_pid) {
    EnumCtx ctx;
    ZeroMemory(&ctx, sizeof(ctx));
    utf8_to_wide(cls, ctx.class_name, 256);
    ctx.filter_pid = filter_pid;
    ctx.post_close = 1;
    EnumWindows(enum_windows_cb, (LPARAM)&ctx);
    fprintf(stdout, "END closed=%d\n", ctx.count);
    fflush(stdout);
}

static void cmd_tray_open(DWORD filter_pid) {
    EnumCtx ctx;
    ZeroMemory(&ctx, sizeof(ctx));
    wcscpy(ctx.class_name, L"Onset.TrayHost");
    ctx.filter_pid = filter_pid;
    ctx.post_tray_open = 1;
    EnumWindows(enum_windows_cb, (LPARAM)&ctx);
    fprintf(stdout, "END posted=%d\n", ctx.count);
    fflush(stdout);
}

/*
 * Posts one key to Onset's window of `filter_pid`, which passes it to the part with the focus.
 */
static void cmd_window_key(DWORD filter_pid, const char *key) {
    static const struct { const char *name; WPARAM key; } keys[] = {
        {"TAB", VK_TAB}, {"SPACE", VK_SPACE}, {"ENTER", VK_RETURN}, {"ESCAPE", VK_ESCAPE}, {"END", VK_END},
    };
    EnumCtx ctx;
    ZeroMemory(&ctx, sizeof(ctx));
    wcscpy(ctx.class_name, L"Onset.Window");
    ctx.filter_pid = filter_pid;
    EnumWindows(enum_windows_cb, (LPARAM)&ctx);
    BOOL ok = FALSE;
    for (size_t i = 0; ctx.first_visible && i < sizeof(keys) / sizeof(keys[0]); ++i) {
        if (strcmp(key, keys[i].name) == 0) {
            ok = PostMessageW(ctx.first_visible, WM_KEYDOWN, keys[i].key, 1);
        }
    }
    fprintf(stdout, "WINDOW_KEY key=%s ok=%d\nEND found=%d\n", key, ok ? 1 : 0, ctx.first_visible ? 1 : 0);
    fflush(stdout);
}

/* Puts `text` in the text field of Onset's window that has the focus. */
static void cmd_window_text(DWORD filter_pid, const char *text) {
    EnumCtx ctx;
    ZeroMemory(&ctx, sizeof(ctx));
    wcscpy(ctx.class_name, L"Onset.Window");
    ctx.filter_pid = filter_pid;
    EnumWindows(enum_windows_cb, (LPARAM)&ctx);
    GUITHREADINFO gui;
    ZeroMemory(&gui, sizeof(gui));
    gui.cbSize = sizeof(gui);
    BOOL ok = FALSE;
    if (ctx.first_visible && GetGUIThreadInfo(GetWindowThreadProcessId(ctx.first_visible, NULL), &gui)
        && gui.hwndFocus && gui.hwndFocus != ctx.first_visible) {
        wchar_t wide[256] = {0};
        MultiByteToWideChar(CP_UTF8, 0, text, -1, wide, 255);
        ok = (BOOL)SendMessageW(gui.hwndFocus, WM_SETTEXT, 0, (LPARAM)wide);
    }
    fprintf(stdout, "WINDOW_TEXT ok=%d\nEND found=%d\n", ok ? 1 : 0, ctx.first_visible ? 1 : 0);
    fflush(stdout);
}

/*
 * Posts one key to the open popup menu (class #32768) of `filter_pid`. The menu's modal loop
 * reads every message of its thread, so the key reaches it whichever window has the focus.
 * Enter goes as the WM_CHAR the loop acts on, the arrows and Escape as WM_KEYDOWN.
 */
static void cmd_menu_key(DWORD filter_pid, const char *key) {
    EnumCtx ctx;
    ZeroMemory(&ctx, sizeof(ctx));
    wcscpy(ctx.class_name, L"#32768");
    ctx.filter_pid = filter_pid;
    EnumWindows(enum_windows_cb, (LPARAM)&ctx);
    BOOL ok = FALSE;
    DWORD err = 0;
    if (ctx.first_visible) {
        if (strcmp(key, "DOWN") == 0) {
            ok = PostMessageW(ctx.first_visible, WM_KEYDOWN, VK_DOWN, 0x01500001);
        } else if (strcmp(key, "UP") == 0) {
            ok = PostMessageW(ctx.first_visible, WM_KEYDOWN, VK_UP, 0x01480001);
        } else if (strcmp(key, "RIGHT") == 0) {
            ok = PostMessageW(ctx.first_visible, WM_KEYDOWN, VK_RIGHT, 0x014D0001);
        } else if (strcmp(key, "ESCAPE") == 0) {
            ok = PostMessageW(ctx.first_visible, WM_KEYDOWN, VK_ESCAPE, 0x00010001);
        } else if (strcmp(key, "ENTER") == 0) {
            ok = PostMessageW(ctx.first_visible, WM_CHAR, L'\r', 0x001C0001);
        }
        err = ok ? 0 : GetLastError();
    }
    fprintf(
        stdout,
        "MENU_KEY key=%s hwnd=0x%llx ok=%d err=%lu\nEND found=%d\n",
        key,
        (unsigned long long)(uintptr_t)ctx.first_visible,
        ok ? 1 : 0,
        (unsigned long)err,
        ctx.first_visible ? 1 : 0
    );
    fflush(stdout);
}

/* Clicks the button on the bar of `filter_pid`: the visible bar window that another one owns. */
static void cmd_bar_click(DWORD filter_pid) {
    HWND hwnd = NULL;
    BOOL ok = FALSE;
    while (!ok && (hwnd = FindWindowExW(NULL, hwnd, L"Onset.RecordingBar", NULL)) != NULL) {
        DWORD pid = 0;
        GetWindowThreadProcessId(hwnd, &pid);
        if (pid == filter_pid && IsWindowVisible(hwnd) && GetWindow(hwnd, GW_OWNER)) {
            ok = PostMessageW(hwnd, WM_LBUTTONDOWN, MK_LBUTTON, MAKELPARAM(16, 16))
                && PostMessageW(hwnd, WM_LBUTTONUP, 0, MAKELPARAM(16, 16));
        }
    }
    fprintf(stdout, "END ok=%d\n", ok ? 1 : 0);
    fflush(stdout);
}

static BOOL CALLBACK print_child_cb(HWND hwnd, LPARAM lparam) {
    (void)lparam;
    static wchar_t text[4096];
    wchar_t cls[64] = {0};
    GetClassNameW(hwnd, cls, 64);
    text[0] = L'\0';
    SendMessageTimeoutW(hwnd, WM_GETTEXT, 4096, (LPARAM)text, SMTO_ABORTIFHUNG, 2000, NULL);
    fprintf(stdout, "CHILD id=%d class_hex=", GetDlgCtrlID(hwnd));
    write_hex_utf8(cls);
    fprintf(stdout, " text_hex=");
    write_hex_utf8(text);
    fprintf(stdout, "\n");
    return TRUE;
}

/* The buttons and text of the visible message box (class #32770) of `filter_pid`. With a button
   id it presses that button, as a click does. */
static void cmd_dialog(DWORD filter_pid, int press) {
    EnumCtx ctx;
    ZeroMemory(&ctx, sizeof(ctx));
    wcscpy(ctx.class_name, L"#32770");
    ctx.filter_pid = filter_pid;
    ctx.min_w = 50;
    ctx.min_h = 50;
    EnumWindows(enum_windows_cb, (LPARAM)&ctx);
    BOOL ok = FALSE;
    if (ctx.first_visible) {
        if (press) {
            HWND button = GetDlgItem(ctx.first_visible, press);
            ok = button && PostMessageW(button, BM_CLICK, 0, 0);
        } else {
            EnumChildWindows(ctx.first_visible, print_child_cb, 0);
        }
    }
    fprintf(stdout, "END found=%d ok=%d\n", ctx.first_visible ? 1 : 0, ok ? 1 : 0);
    fflush(stdout);
}

/*
 * Test-only Windows window inspector / closer for Step 6c (Onset.exe check).
 * Runs in interactive stdin/stdout mode so polling visibility and posting
 * WM_CLOSE incur zero Wine process-launch overhead.
 */
int wmain(int argc, wchar_t **argv) {
    if (argc >= 2 && wcscmp(argv[1], L"--interactive") == 0) {
        fprintf(stdout, "PROBE_READY pid=%lu\n", (unsigned long)GetCurrentProcessId());
        fflush(stdout);
        char line[1024];
        while (fgets(line, sizeof(line), stdin) != NULL) {
            size_t len = strlen(line);
            while (len > 0 && (line[len - 1] == '\r' || line[len - 1] == '\n')) {
                line[--len] = '\0';
            }
            char cmd[64] = {0};
            char cls[256] = {0};
            unsigned long pid = 0;
            int min_count = 1;
            int min_w = 1;
            int min_h = 1;
            unsigned long timeout_ms = 5000;

            if (strcmp(line, "QUIT") == 0) {
                return 0;
            } else if (strcmp(line, "FG") == 0) {
                print_fg_line();
                fprintf(stdout, "END\n");
                fflush(stdout);
            } else if (sscanf(line, "LIST %255s %lu", cls, &pid) >= 1) {
                cmd_list(cls, (DWORD)pid);
            } else if (sscanf(line, "WAIT_VISIBLE %255s %lu %d %d %d %lu",
                              cls, &pid, &min_count, &min_w, &min_h, &timeout_ms) == 6) {
                cmd_wait_visible(cls, (DWORD)pid, min_count, min_w, min_h, timeout_ms);
            } else if (sscanf(line, "WAIT_HIDDEN %255s %lu %lu", cls, &pid, &timeout_ms) == 3) {
                cmd_wait_hidden(cls, (DWORD)pid, timeout_ms);
            } else if (sscanf(line, "CLOSE %255s %lu", cls, &pid) >= 1) {
                cmd_close(cls, (DWORD)pid);
            } else if (sscanf(line, "TRAY_OPEN %lu", &pid) == 1) {
                cmd_tray_open((DWORD)pid);
            } else if (sscanf(line, "DIALOG_PRESS %lu %d", &pid, &min_count) == 2) {
                cmd_dialog((DWORD)pid, min_count);
            } else if (sscanf(line, "DIALOG %lu", &pid) == 1) {
                cmd_dialog((DWORD)pid, 0);
            } else if (sscanf(line, "WINDOW_KEY %lu %63s", &pid, cmd) == 2) {
                cmd_window_key((DWORD)pid, cmd);
            } else if (sscanf(line, "WINDOW_TEXT %lu %63[^\r\n]", &pid, cmd) == 2) {
                cmd_window_text((DWORD)pid, cmd);
            } else if (sscanf(line, "BAR_CLICK %lu", &pid) == 1) {
                cmd_bar_click((DWORD)pid);
            } else if (sscanf(line, "MENU_KEY %lu %63s", &pid, cmd) == 2) {
                cmd_menu_key((DWORD)pid, cmd);
            } else {
                sscanf(line, "%63s", cmd);
                fprintf(stdout, "ERR unknown_cmd=%s\nEND\n", cmd);
                fflush(stdout);
            }
        }
        return 0;
    }

    fprintf(stderr, "usage: win-probe.exe --interactive\n");
    return 2;
}
