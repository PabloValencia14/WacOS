// Offline test. No credential providers, keyboard hooks or live sign-in windows.
#include <windows.h>
#include <objbase.h>
#include <gdiplus.h>
#include <wrl/client.h>
#include "macfundo.h"
#include "macwallpaper.h"

using Microsoft::WRL::ComPtr;
#define CHECK(expr) do { if (!(expr)) { printf("Failed at line %d: %s\n", __LINE__, #expr); return 1; } } while (0)

static int CheckLayout()
{
    int layouts = 0;
    for (SIZE screen : {SIZE{1024, 600}, {1280, 720}, {1594, 900}, {1920, 1080},
                        {2560, 1440}, {3440, 1440}, {3840, 2160}, {1080, 1920}})
        for (auto dpi : {96, 120, 144, 168, 192, 240})
        {
            float d = SignIn::Scale(screen.cy, dpi);
            auto rc = SignIn::FieldBounds(screen.cx, screen.cy, d);
            auto s = SignIn::FieldSize(d);
            CHECK(rc.right - rc.left == s.cx && rc.bottom - rc.top == s.cy);
            CHECK(abs(rc.right + rc.left - screen.cx) <= 1);
            CHECK(rc.left > 0 && rc.right < screen.cx && rc.bottom + 44*d <= screen.cy);
            CHECK(rc.top - 120*d > 220*d);
            for (int length : {1, 4, 6, 9, 20, 21, 64, 127})
                for (bool pin : {false, true})
                {
                    auto m = SignIn::FieldMarks((float)s.cx, d, length, pin);
                    CHECK(m.count == (std::min)(length, 20) && m.radius > 0);
                    CHECK(m.first > m.radius && m.Last() + m.radius < s.cx - 30*d);
                    CHECK(!pin || fabsf(m.first + m.Last() - s.cx) < .001f);
                }
            ++layouts;
        }
    for (auto msg : {WM_CHAR, WM_IME_CHAR, WM_UNICHAR})
    {
        for (int c = 32; c <= 0xffff; ++c)
        {
            bool allowed = (c >= '0' && c <= '9') || (msg == WM_UNICHAR && c == UNICODE_NOCHAR);
            CHECK(SignIn::RejectInput(true, msg, c) == !allowed);
            CHECK(!SignIn::RejectInput(false, msg, c));
        }
        for (int key : {VK_BACK, VK_TAB, VK_RETURN, VK_ESCAPE})
            CHECK(!SignIn::RejectInput(true, msg, key));
    }
    CHECK(SignIn::RejectInput(true, WM_PASTE, 0));
    CHECK(!SignIn::RejectInput(false, WM_PASTE, 0));
    CHECK(!SignIn::RejectInput(true, WM_KEYDOWN, VK_NUMPAD7));
    printf("Passed %d layouts, mask positioning and numeric / unrestricted input checks\n", layouts);
    return 0;
}

static int CheckGlyphs(IDWriteFactory* dw)
{
    for (auto code : {L"\xDBC0\xDC7C", L"\xDBC0\xDE6B", L"\xDBC0\xDE6A", L"\xDBC0\xDDF3",
                      L"\xDBC0\xDDFF", L"\xDBC0\xDFA1", L"\xDBC0\xDE6C", L"\xDBC3\xDEF5",
                      L"\xDBC1\xDFD6", L"\xDBC1\xDC8A"})
    {
        auto icon = MacSimbolo(dw, code);
        CHECK(MacHasGlyph(dw, icon.familia, icon.texto[0]));
        CHECK(wcscmp(icon.familia, L"Segoe UI") != 0);
    }
    printf("Passed 10 system icon checks\n");
    return 0;
}

// Exercise the same vector field and icons without starting a compositor on the desktop.
static int DrawFixture(IDWriteFactory* dw, HBITMAP out, int w, int h, UINT dpi)
{
    HDC mem = CreateCompatibleDC(nullptr);
    CHECK(mem);
    auto old = SelectObject(mem, out);
    ComPtr<ID2D1Factory> factory;
    ComPtr<ID2D1DCRenderTarget> dc;
    CHECK(SUCCEEDED(D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, factory.GetAddressOf())));
    auto props = D2D1::RenderTargetProperties(D2D1_RENDER_TARGET_TYPE_SOFTWARE,
        D2D1::PixelFormat(DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_IGNORE), 96, 96);
    CHECK(SUCCEEDED(factory->CreateDCRenderTarget(&props, &dc)));
    RECT bounds{0, 0, w, h};
    CHECK(SUCCEEDED(dc->BindDC(mem, &bounds)));
    dc->BeginDraw();
    ComPtr<ID2D1SolidColorBrush> b;
    CHECK(SUCCEEDED(dc->CreateSolidColorBrush(D2D1::ColorF(1,1,1), &b)));
    float d = SignIn::Scale(h, dpi), cx = w * .5f;
    auto r = SignIn::FieldBounds(w, h, d);
    auto p = D2D1::RectF((float)r.left, (float)r.top, (float)r.right, (float)r.bottom);
    SignIn::PaintGlass(dc.Get(), b.Get(), p, d, 1);
    SignIn::PaintMarks(dc.Get(), b.Get(), p, d, 6, true, 1);
    b->SetColor(D2D1::ColorF(.26f, .32f, .44f));
    dc->FillEllipse(D2D1::Ellipse({cx, p.top-82*d}, 34*d, 34*d), b.Get());
    SignIn::PaintAccounts(dc.Get(), cx, p.top-82*d, 2.4f*d);
    b->SetColor(D2D1::ColorF(1,1,1));
    ComPtr<IDWriteTextFormat> label;
    CHECK(SUCCEEDED(dw->CreateTextFormat(L"Segoe UI", nullptr, DWRITE_FONT_WEIGHT_SEMI_BOLD,
        DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, 16*d, MacIdiomaLocale(), &label)));
    label->SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
    label->SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    dc->DrawText(L"Alex", 4, label.Get(), D2D1::RectF(0, p.top-37*d, (float)w, p.top-9*d), b.Get());
    float k = dpi / 96.f;
    ComPtr<IDWriteTextLayout> layout;
    layout.Attach(MacLayout(dw, MacInputName(), L"Segoe UI", 13*k, DWRITE_FONT_WEIGHT_SEMI_BOLD, 200*k));
    DWRITE_TEXT_METRICS metrics{};
    CHECK(layout && SUCCEEDED(layout->GetMetrics(&metrics)));
    SignIn::PaintAccounts(dc.Get(), w-156*k-metrics.width, 18*k, k);
    CHECK(SUCCEEDED(dc->EndDraw()));
    SelectObject(mem, old);
    DeleteDC(mem);
    return 0;
}

int wmain(int argc, wchar_t** argv)
{
    if (argc != 6 && argc != 7)
    {
        puts("usage: signin_check image.jpg output.png width height dpi [transparent]");
        return 2;
    }
    CHECK(CheckLayout() == 0);
    CHECK(SUCCEEDED(CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED)));
    ComPtr<IDWriteFactory> dw;
    CHECK(SUCCEEDED(DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED, __uuidof(IDWriteFactory),
        reinterpret_cast<IUnknown**>(dw.GetAddressOf()))));
    CHECK(CheckGlyphs(dw.Get()) == 0);
    int w = _wtoi(argv[3]), h = _wtoi(argv[4]), dpi = _wtoi(argv[5]);
    CHECK(w >= 800 && w <= 8192 && h >= 480 && h <= 8192 && dpi >= 72 && dpi <= 480);
    ULONGLONG start = GetTickCount64();
    HBITMAP wall = MacLoadJpg(argv[1]);
    BITMAP bm{};
    CHECK(wall && GetObjectW(wall, sizeof(bm), &bm));
    CHECK(bm.bmWidth <= 4096 && bm.bmHeight <= 4096);
    printf("Decoded %ld x %ld in %llu ms\n", bm.bmWidth, bm.bmHeight, GetTickCount64()-start);
    g_macFundoCamada = argc == 7;
    start = GetTickCount64();
    HBITMAP out = MacComposeBackground(wall, w, h, nullptr, 0, 2, nullptr, dpi);
    CHECK(out);
    printf("Composed %d x %d at %d dpi in %llu ms\n", w, h, dpi, GetTickCount64()-start);
    if (!g_macFundoCamada) CHECK(DrawFixture(dw.Get(), out, w, h, dpi) == 0);
    DIBSECTION dib{};
    CHECK(GetObjectW(out, sizeof(dib), &dib) && dib.dsBm.bmBits);
    auto pixels = static_cast<const DWORD*>(dib.dsBm.bmBits);
    if (g_macFundoCamada)
    {
        CHECK((pixels[(h/2)*w+w/2] >> 24) == 0);
        float d = SignIn::Scale(h, dpi);
        size_t glass = 0;
        for (int y = int(115*d); y < int(212*d); ++y)
            for (int x = w/2-int(165*d); x <= w/2+int(165*d); ++x)
                if (x >= 0 && x < w && y < h && (pixels[y*w+x] >> 24) > 160) ++glass;
        CHECK(glass > 1000*d*d);
    }
    else
    {
        float d = SignIn::Scale(h, dpi);
        auto r = SignIn::FieldBounds(w, h, d);
        auto dots = SignIn::FieldMarks((float)(r.right-r.left), d, 6, true);
        int y = (r.top+r.bottom)/2;
        for (int i = 0; i < 6; ++i)
        {
            int x = r.left + lroundf(dots.first+i*dots.spacing);
            CHECK((pixels[y*w+x] & 0x00ffffff) == 0x00ffffff);
        }
    }
    Gdiplus::GdiplusStartupInput input;
    ULONG_PTR token;
    CHECK(Gdiplus::GdiplusStartup(&token, &input, nullptr) == Gdiplus::Ok);
    {
        Gdiplus::Bitmap result(w, h, w*4, PixelFormat32bppPARGB, (BYTE*)dib.dsBm.bmBits);
        CLSID png{0x557cf406, 0x1a04, 0x11d3, {0x9a,0x73,0x00,0x00,0xf8,0x1e,0xf3,0x2e}};
        CHECK(result.Save(argv[2], &png, nullptr) == Gdiplus::Ok);
    }
    Gdiplus::GdiplusShutdown(token);
    DeleteObject(out);
    DeleteObject(wall);
    dw.Reset();
    CoUninitialize();
    return 0;
}
