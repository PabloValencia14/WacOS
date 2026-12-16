// Standalone settings preview. This executable never loads the sign-in DLL.
#include <windows.h>
#include <shellapi.h>
#include <commctrl.h>
#include <string>
#include "macfundo.h"
#include "macwallpaper.h"
#pragma comment(linker,"/manifestdependency:\"type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'\"")

namespace {
HWND clockStyle, cycle, hour, motion, apply;
HBITMAP photo, preview;
HFONT body, heading;
int lang, width = 640, height = 360;
const wchar_t* tr(const wchar_t* en, const wchar_t* es, const wchar_t* pt) {
    return lang == 1 ? es : lang == 2 ? pt : en;
}
UINT selection() {
    return UINT(SendMessageW(clockStyle, CB_GETCURSEL, 0, 0)) * 2 |
        (SendMessageW(cycle, BM_GETCHECK, 0, 0) == BST_CHECKED ? 1 : 0) |
        (SendMessageW(motion, BM_GETCHECK, 0, 0) == BST_CHECKED ? 8 : 0);
}
void redraw(HWND window) {
    int index = (int)SendMessageW(hour, CB_GETCURSEL, 0, 0);
    int times[] = {-1, 7, 13, 19, 23};
    auto next = MacComposeBackground(photo, width, height, nullptr, 0, 2, nullptr,
        72, selection(), times[index >= 0 && index < 5 ? index : 0]);
    if (preview) DeleteObject(preview);
    preview = next;
    RECT rc{20, 54, 20 + width, 54 + height};
    InvalidateRect(window, &rc, TRUE);
    EnableWindow(apply, selection() != Appearance::Read());
}
void save(HWND window) {
    wchar_t exe[MAX_PATH]{}, args[32]{};
    if (!GetModuleFileNameW(nullptr, exe, MAX_PATH)) return;
    swprintf_s(args, L"--apply %u", selection());
    SHELLEXECUTEINFOW info{sizeof(info)};
    info.hwnd = window;
    info.fMask = SEE_MASK_NOCLOSEPROCESS;
    info.lpFile = exe;
    info.lpParameters = args;
    info.lpVerb = L"runas";
    info.nShow = SW_HIDE;
    if (!ShellExecuteExW(&info)) return;
    DWORD code = 1;
    if (info.hProcess) {
        if (WaitForSingleObject(info.hProcess, 10000) == WAIT_OBJECT_0)
            GetExitCodeProcess(info.hProcess, &code);
        CloseHandle(info.hProcess);
    }
    if (code || Appearance::Read() != selection())
        MessageBoxW(window, tr(L"Could not save appearance.", L"No se pudo guardar la apariencia.", L"NÃ£o foi possÃ­vel salvar a aparÃªncia."), L"AuthUX", MB_ICONERROR);
    else DestroyWindow(window);
}
LRESULT CALLBACK Window(HWND window, UINT msg, WPARAM w, LPARAM l) {
    switch (msg) {
    case WM_CREATE: {
        auto control = [&](const wchar_t* type, const wchar_t* label, DWORD style, int x, int y, int cx, int cy, int id) {
            HWND h = CreateWindowExW(0, type, label, WS_CHILD | WS_VISIBLE | style, x,y,cx,cy,window,
                (HMENU)(INT_PTR)id, GetModuleHandleW(nullptr), nullptr);
            SendMessageW(h, WM_SETFONT, (WPARAM)(id == 10 ? heading : body), TRUE);
            return h;
        };
        control(L"STATIC",tr(L"Lock Screen",L"Pantalla de bloqueo",L"Tela de bloqueio"),0,20,13,370,33,10);
        hour = control(L"COMBOBOX",L"", CBS_DROPDOWNLIST | WS_TABSTOP,440,14,220,210,31);
        for (auto s : {tr(L"Now",L"Ahora",L"Agora"),L"07:00",L"13:00",L"19:00",L"23:00"})
            SendMessageW(hour,CB_ADDSTRING,0,(LPARAM)s);
        SendMessageW(hour,CB_SETCURSEL,0,0);
        control(L"STATIC",tr(L"Clock",L"Reloj",L"RelÃ³gio"),0,20,432,135,25,11);
        clockStyle = control(L"COMBOBOX",L"",CBS_DROPDOWNLIST | WS_TABSTOP,160,428,205,160,32);
        for (auto s : {L"Liquid Glass",tr(L"Fine glass",L"Cristal fino",L"Vidro fino"),tr(L"Solid white",L"Blanco sÃ³lido",L"Branco sÃ³lido"),tr(L"Frosted glass",L"Cristal esmerilado",L"Vidro fosco")})
            SendMessageW(clockStyle, CB_ADDSTRING,0,(LPARAM)s);
        cycle = control(L"BUTTON",tr(L"Adaptive daylight",L"Luz segÃºn la hora",L"Luz conforme a hora"),BS_AUTOCHECKBOX | WS_TABSTOP,20,465,300,28,3);
        motion = control(L"BUTTON",tr(L"Reduce motion",L"Reducir movimiento",L"Reduzir movimento"),BS_AUTOCHECKBOX | WS_TABSTOP,365,465,280,28,4);
        apply = control(L"BUTTON",tr(L"Apply",L"Aplicar",L"Aplicar"),BS_DEFPUSHBUTTON | WS_TABSTOP,524,507,136,35,IDOK+20);
        SendMessageW(apply, BCM_SETSHIELD,0,TRUE);
        control(L"BUTTON",tr(L"Cancel",L"Cancelar",L"Cancelar"),WS_TABSTOP,398,507,116,35,22);
        control(L"STATIC",photo ? tr(L"Time is for preview only.",L"La hora solo cambia en la vista previa.",L"A hora sÃ³ muda na prÃ©via.") :
            tr(L"Choose a custom photo in Settings.",L"Elige una foto en Ajustes.",L"Escolha uma foto nos ajustes."),0,20,514,370,30,12);
        UINT style = Appearance::Read();
        SendMessageW(clockStyle,CB_SETCURSEL,(style & 6)/2,0);
        SendMessageW(cycle,BM_SETCHECK,style & 1,0);
        SendMessageW(motion,BM_SETCHECK,(style & 8) != 0,0);
        redraw(window);
        return 0;
    }
    case WM_COMMAND:
        if (LOWORD(w) == 22 || LOWORD(w) == IDCANCEL) DestroyWindow(window);
        else if (LOWORD(w) == 21 && HIWORD(w) == BN_CLICKED) save(window);
        else if (LOWORD(w) == 4) EnableWindow(apply, selection() != Appearance::Read());
        else if (HIWORD(w) == CBN_SELCHANGE || HIWORD(w) == BN_CLICKED) redraw(window);
        return 0;
    case WM_PAINT: {
        PAINTSTRUCT ps{};
        HDC dc = BeginPaint(window,&ps);
        if (preview) {
            HDC src = CreateCompatibleDC(dc);
            auto old = SelectObject(src,preview);
            auto round = CreateRoundRectRgn(20,54,21+width,55+height,24,24);
            ExtSelectClipRgn(dc,round,RGN_AND);
            BitBlt(dc,20,54,width,height,src,0,0,SRCCOPY);
            SelectObject(src,old);
            DeleteDC(src);
            DeleteObject(round);
        }
        EndPaint(window,&ps);
        return 0;
    }
    case WM_DESTROY: PostQuitMessage(0); return 0;
    }
    return DefWindowProcW(window,msg,w,l);
}
}

int WINAPI wWinMain(HINSTANCE instance,HINSTANCE,LPWSTR args,int show) {
    if (wcsncmp(args,L"--apply ",8) == 0) {
        wchar_t* end = nullptr;
        auto v = wcstoul(args+8,&end,10);
        if (end == args+8 || *end || v > 15) return 2;
        for (auto folder : {L"C:\\Windows\\Web",L"C:\\Windows\\Web\\Screen",L"C:\\Windows\\Web\\Screen\\macOS"}) {
            DWORD a = GetFileAttributesW(folder);
            if (a == INVALID_FILE_ATTRIBUTES || (a & FILE_ATTRIBUTE_REPARSE_POINT)) return 3;
        }
        DWORD a = GetFileAttributesW(Appearance::File);
        if (a != INVALID_FILE_ATTRIBUTES && (a & FILE_ATTRIBUTE_REPARSE_POINT)) return 4;
        return WritePrivateProfileStringW(L"Appearance",L"Style",std::to_wstring(v).c_str(),Appearance::File)
            && Appearance::Read() == v ? 0 : 5;
    }
    lang = !wcscmp(args,L"es") ? 1 : !wcscmp(args,L"pt") ? 2 : 0;
    if (FAILED(CoInitializeEx(nullptr,COINIT_APARTMENTTHREADED))) return 1;
    photo = MacLoadJpg(Appearance::Photo);
    // Keep only a display-sized copy in the preview process.
    BITMAP original{};
    if (photo && GetObjectW(photo, sizeof(original), &original) &&
        original.bmWidth > 960 && original.bmHeight > 540) {
        double ratio = (std::max)(960.0 / original.bmWidth, 540.0 / original.bmHeight);
        int x = int(original.bmWidth * ratio + .5), y = int(original.bmHeight * ratio + .5);
        HDC src = CreateCompatibleDC(nullptr), dst = CreateCompatibleDC(nullptr);
        BITMAPINFO bi{};
        bi.bmiHeader = {sizeof(BITMAPINFOHEADER),x,-y,1,32,BI_RGB};
        void* pixels = nullptr;
        auto scaledBitmap = CreateDIBSection(nullptr,&bi,DIB_RGB_COLORS,&pixels,nullptr,0);
        if (src && dst && scaledBitmap) {
            auto a = SelectObject(src,photo), b = SelectObject(dst,scaledBitmap);
            SetStretchBltMode(dst,HALFTONE);
            SetBrushOrgEx(dst,0,0,nullptr);
            BOOL ok = StretchBlt(dst,0,0,x,y,src,0,0,original.bmWidth,original.bmHeight,SRCCOPY);
            SelectObject(src,a);
            SelectObject(dst,b);
            if (ok) { DeleteObject(photo); photo = scaledBitmap; scaledBitmap = nullptr; }
        }
        if (scaledBitmap) DeleteObject(scaledBitmap);
        if (src) DeleteDC(src);
        if (dst) DeleteDC(dst);
    }
    if (!wcscmp(args,L"--test")) {
        if (!photo) return 6;
        DWORD previous = 0;
        for (UINT v : {0u,1u,3u,5u,7u,9u}) {
            for (int h : {7,13,19,23}) {
                auto img = MacComposeBackground(photo,width,height,nullptr,0,2,nullptr,72,v,h);
                BITMAP bmp{};
                if (!img || !GetObjectW(img,sizeof(bmp),&bmp) || !bmp.bmBits) return 7;
                DWORD pixel = ((DWORD*)bmp.bmBits)[180*width+320];
                if (h != 7 && (v & 1) && previous == pixel) return 8;
                previous = pixel;
                DeleteObject(img);
            }
        }
        DeleteObject(photo);
        CoUninitialize();
        return 0;
    }
    body = CreateFontW(-16,0,0,0,400,0,0,0,DEFAULT_CHARSET,0,0,CLEARTYPE_QUALITY,0,L"Segoe UI");
    heading = CreateFontW(-23,0,0,0,600,0,0,0,DEFAULT_CHARSET,0,0,CLEARTYPE_QUALITY,0,L"Segoe UI");
    WNDCLASSW wc{};
    wc.lpfnWndProc = Window;
    wc.hInstance = instance;
    wc.hCursor = LoadCursorW(nullptr,MAKEINTRESOURCEW(32512));
    wc.hbrBackground = GetSysColorBrush(COLOR_BTNFACE);
    wc.lpszClassName = L"WacOSAuthUXAppearance";
    RegisterClassW(&wc);
    RECT r{0,0,680,560};
    DWORD style = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
    AdjustWindowRect(&r,style,FALSE);
    auto window = CreateWindowW(wc.lpszClassName,L"WacOS  Â·  AuthUX",style,CW_USEDEFAULT,CW_USEDEFAULT,
        r.right-r.left,r.bottom-r.top,nullptr,nullptr,instance,nullptr);
    if (!window) return 9;
    if (!wcscmp(args,L"--ui-test")) {
        if (!IsWindow(clockStyle) || !IsWindow(cycle) || !IsWindow(motion) || !preview) return 10;
        SendMessageW(clockStyle, CB_SETCURSEL, 2, 0);
        SendMessageW(hour, CB_SETCURSEL, 4, 0);
        SendMessageW(window, WM_COMMAND, MAKEWPARAM(32,CBN_SELCHANGE), (LPARAM)clockStyle);
        if (!preview || (selection() & 6) != 4) return 11;
        DestroyWindow(window);
    } else ShowWindow(window,show);
    MSG m{};
    while (GetMessageW(&m,nullptr,0,0)>0) {
        if (!IsDialogMessageW(window,&m)) { TranslateMessage(&m); DispatchMessageW(&m); }
    }
    if (preview) DeleteObject(preview);
    if (photo) DeleteObject(photo);
    DeleteObject(body);
    DeleteObject(heading);
    CoUninitialize();
    return 0;
}
