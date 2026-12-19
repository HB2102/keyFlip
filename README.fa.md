<div align="center">

<img src="assets/keyflip.png" width="96" alt="KeyFlip">

# KeyFlip

**با زبان اشتباه تایپ کردی؟ با یک کلید میانبر درستش کن.**

### ⬇ دانلود برای [ویندوز](https://github.com/HB2102/keyFlip/releases/latest/download/KeyFlip-Setup.exe) · [اوبونتو / مینت / دبیان](https://github.com/HB2102/keyFlip/releases/latest/download/keyflip_amd64.deb) · [بقیه‌ی لینوکس‌ها](https://github.com/HB2102/keyFlip/releases/latest/download/keyflip-linux-x86_64.tar.gz)

[English](README.md)

<img src="docs/demo.svg" width="720" alt="تبدیل sghl o,fd به سلام خوبی با Win+Alt+Space">

</div>

<div dir="rtl">

می‌خواستی بنویسی «سلام خوبی» ولی کیبورد روی انگلیسی بود و شد `sghl o,fd`؟ یا به‌جای `hello` نوشتی «اثممخ»؟
لازم نیست دوباره تایپ کنی. کلید **Win+Alt+Space** را بزن تا متن درست شود و زبان کیبورد هم عوض شود.

## امکانات

- **یک کلید برای هر دو جهت:** خودش تشخیص می‌دهد متن باید فارسی شود یا انگلیسی.
- **بدون انتخاب متن:** اگر چیزی انتخاب نکرده باشی، آخرین کلمه را درست می‌کند.
- **بی‌سروصدا:** فقط یک آیکون کنار ساعت دارد و به دسترسی Administrator نیاز ندارد.
- **سبک:** حجمش روی ویندوز نیم مگابایت و روی لینوکس ۲ مگابایت است و در حالت بیکار CPU مصرف نمی‌کند.
- **امن:** کلیدهایی را که می‌زنی نمی‌بیند و ثبت نمی‌کند و به اینترنت وصل نمی‌شود.
- **سازگار با بازی:** وقتی برنامه‌ای تمام‌صفحه است، کلید میانبر را آزاد می‌کند.
- **حفظ کلیپ‌بورد:** هر چیزی که قبلاً کپی کرده بودی، حتی عکس، سر جایش برمی‌گردد.

## نصب

| سیستم | دانلود | روش نصب |
|---|---|---|
| **ویندوز** ۱۰ و ۱۱ | [KeyFlip-Setup.exe](https://github.com/HB2102/keyFlip/releases/latest/download/KeyFlip-Setup.exe) | بازش کن و مراحل را جلو برو |
| **ویندوز**، بدون نصب | [keyflip.exe](https://github.com/HB2102/keyFlip/releases/latest/download/keyflip.exe) | فقط اجرایش کن |
| **اوبونتو، مینت، دبیان** | [keyflip_amd64.deb](https://github.com/HB2102/keyFlip/releases/latest/download/keyflip_amd64.deb) | `sudo apt install ./keyflip_amd64.deb` |
| **بقیه‌ی لینوکس‌ها** | [keyflip-linux-x86_64.tar.gz](https://github.com/HB2102/keyFlip/releases/latest/download/keyflip-linux-x86_64.tar.gz) | از حالت فشرده دربیاور و `./keyflip/install.sh` را اجرا کن |

روی لینوکس به نشست X11 نیاز داری؛ [پایین‌تر](#لینوکس) توضیح داده شده. نسخه‌های قبلی در [صفحه‌ی Releases](https://github.com/HB2102/keyFlip/releases) هستند.

### ویندوز

به ویندوز ۱۰ (نسخه‌ی 1809 به بعد) یا ویندوز ۱۱ نسخه‌ی ۶۴ بیتی نیاز دارد.

1. فایل [**KeyFlip-Setup.exe**](https://github.com/HB2102/keyFlip/releases/latest/download/KeyFlip-Setup.exe) را دانلود کن.
2. بازش کن و مراحل را جلو برو. اگر می‌خواهی با روشن شدن ویندوز اجرا شود، تیک *Start KeyFlip with Windows* را نگه دار.
3. آیکون KeyFlip کنار ساعت می‌آید. اگر ندیدی، روی فلش **^** بزن.

اگر صفحه‌ی آبی «Windows protected your PC» آمد، دلیلش این است که برنامه امضای دیجیتال ندارد.
روی **More info** و بعد **Run anyway** بزن.

**نسخه‌ی بدون نصب:** فایل [keyflip.exe](https://github.com/HB2102/keyFlip/releases/latest/download/keyflip.exe) را در یک پوشه‌ی ثابت بگذار و اجرا کن.

**به‌روزرسانی:** نصب‌کننده‌ی نسخه‌ی جدید را اجرا کن. تنظیماتت حفظ می‌شود.

**حذف:** از *Settings → Apps → KeyFlip → Uninstall*.

### لینوکس

به یک سیستم ۶۴ بیتی و نشست **X11 (Xorg)** نیاز دارد. زبان انگلیسی و فارسی هر دو باید در تنظیمات کیبورد اضافه شده باشند.

**هنوز روی Wayland کار نمی‌کند** و نسخه‌های جدید اوبونتو و فدورا پیش‌فرض Wayland هستند. با دستور `echo $XDG_SESSION_TYPE` می‌توانی ببینی
کدام را داری. اگر دسکتاپت گزینه‌اش را دارد، در صفحه‌ی ورود نشست Xorg را انتخاب کن. لینوکس مینت، Xfce و MATE معمولاً از قبل X11 هستند.

**اوبونتو، مینت و دبیان:** بعد از نصب، KeyFlip را از منوی برنامه‌ها اجرا کن.

</div>

```bash
wget https://github.com/HB2102/keyFlip/releases/latest/download/keyflip_amd64.deb
sudo apt install ./keyflip_amd64.deb
```

<div dir="rtl">

**بقیه‌ی توزیع‌ها** (بدون نیاز به root):

</div>

```bash
wget https://github.com/HB2102/keyFlip/releases/latest/download/keyflip-linux-x86_64.tar.gz
tar xzf keyflip-linux-x86_64.tar.gz
./keyflip/install.sh
```

<div dir="rtl">

**حذف:** `sudo apt remove keyflip` یا `./keyflip/install.sh --uninstall`

## استفاده

- **یک جمله:** متن را انتخاب کن و **Win+Alt+Space** را بزن.
- **آخرین کلمه:** بدون انتخاب چیزی، فقط **Win+Alt+Space** را بزن.

با کلیک روی آیکون کنار ساعت می‌توانی برنامه را موقتاً متوقف کنی (Pause)، اجرای خودکار را روشن یا خاموش کنی،
تنظیمات را باز کنی یا از برنامه خارج شوی.

## عوض کردن کلید میانبر

1. از منوی آیکون، **Open settings** را بزن.
2. خط `hotkey` را عوض کن و فایل را ذخیره کن. مثلاً:

</div>

```toml
hotkey = "Ctrl+Alt+K"
```

<div dir="rtl">

3. یک بار دیگر منوی آیکون را باز کن تا تغییر اعمال شود.

بقیه‌ی تنظیمات در [راهنمای انگلیسی](README.md#settings) توضیح داده شده‌اند.

## اگر کار نکرد

- ببین آیکون کنار ساعت هست و کم‌رنگ (Pause) نیست.
- شاید برنامه‌ی دیگری از همین کلید میانبر استفاده می‌کند. یک کلید دیگر انتخاب کن.
- در پنجره‌هایی که با دسترسی Administrator اجرا شده‌اند کار نمی‌کند. این محدودیت خود ویندوز است.
- روی لینوکس، در نشست Wayland و پنجره‌های ترمینال کار نمی‌کند.
- در برنامه‌های تمام‌صفحه عمداً غیرفعال می‌شود.
- اگر مشکل حل نشد، [یک issue باز کن](https://github.com/HB2102/keyFlip/issues).

</div>
