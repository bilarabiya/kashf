<div align="center" dir="rtl">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/header-dark.png">
  <img alt="كشف" width="420" src="images/header-light.png">
</picture>

### ابحث في الكتب العربية المصورة وانسخ منها

<p align="center" dir="rtl">
<a href="https://github.com/bilarabiya/kashf/releases/latest"><picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/bilarabiya/.github/main/badges/kashf/version-dark.svg"><img alt="الإصدار" src="https://raw.githubusercontent.com/bilarabiya/.github/main/badges/kashf/version-light.svg"></picture></a>
<a href="https://github.com/bilarabiya/kashf/actions/workflows/test.yml"><picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/bilarabiya/.github/main/badges/kashf/tests-dark.svg"><img alt="الاختبارات" src="https://raw.githubusercontent.com/bilarabiya/.github/main/badges/kashf/tests-light.svg"></picture></a>
<a href="https://github.com/bilarabiya/kashf/blob/main/LICENSE"><picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/bilarabiya/.github/main/badges/kashf/license-dark.svg"><img alt="الرخصة" src="https://raw.githubusercontent.com/bilarabiya/.github/main/badges/kashf/license-light.svg"></picture></a>
<a href="https://aur.archlinux.org/packages/kashf"><picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/bilarabiya/.github/main/badges/kashf/aur-dark.svg"><img alt="AUR" src="https://raw.githubusercontent.com/bilarabiya/.github/main/badges/kashf/aur-light.svg"></picture></a>
<a href="https://bilarabiya.github.io/projects/kashf/"><picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/bilarabiya/.github/main/badges/kashf/page-dark.svg"><img alt="الشرح في الموقع" src="https://raw.githubusercontent.com/bilarabiya/.github/main/badges/kashf/page-light.svg"></picture></a>
</p>

</div>

<div dir="rtl">

كثير من الكتب العربية ملفات PDF صفحاتها صُوَر. تقرؤها بعينك، لكنك لا تجد فيها كلمة ولا تنسخ منها سطرا.

يقرأ كشفٌ هذه الصور، ويصنع نسخة من الكتاب بالشكل نفسه، وراء صفحاتها نص مخفي تبحث فيه وتنسخ منه. يعمل كله في جهازك، ولا يرسل شيئا.

</div>

<p align="center"><img alt="لا يجد البحث الكلمة في الملف المصور، ثم يجدها بعد كشفٍ" src="images/demo.gif"></p>

<p align="center" dir="rtl">الصفحة في هذا العرض صنعناها نحن، ونتائج الكتب الحقيقية في الأسفل.</p>

<div dir="rtl">

## التثبيت

بالأمر [ضبط](https://github.com/bilarabiya/dabt):

</div>

```sh
dabt add scan
```

<div dir="rtl">

أو نزّل الملف من [صفحة الإصدارات](https://github.com/bilarabiya/kashf/releases). هو برنامج واحد حجمه 21 ميغابايت، لا يحتاج إلى شيء معه، ويعمل على أي توزيعة لينكس على أجهزة إنتل و AMD ذات 64 بت.

## الاستعمال

</div>

```sh
kashf book.pdf
kashf book.pdf -p 10-20
kashf book.pdf -o new.pdf
kashf book.pdf --plain
```

<div dir="rtl">

يكتب ملفين بجانب الكتاب، ولا يغير الأصل:

1. `book.kashf.pdf`: الكتاب نفسه، وفيه النص المخفي.
2. `book.txt`: النص وحده، وبعد كل كلمة يشك فيها `[؟]`. و <code dir="ltr">--plain</code> يحذف هذه العلامات.

إن أوقفته ثم شغلته من جديد أكمل من حيث توقف. ويقرأ الصفحة المقلوبة، ويبدأ من اليمين إن كان في الصورة صفحتان، ويترك الصفحة التي فيها نص من قبل.

## كم يصيب

قسناه على 15 كتابا مطبوعا من ويكي مصدر لم يرها من قبل، راجع القرّاء نصها. وهذا متوسط الكلمات الصحيحة، من غير حساب الهمزات:

1. كشف: 93.5%، وأضعف كتاب 84%.
2. Tesseract 5.5: ‏61.6%، وهي أفضل نتيجتيه.

وإذا حسبنا الهمزات أصاب كشفٌ 87.2%.

وضع العلامة `[؟]` على 11.6% من الكلمات، فأمسكت 65% من الأخطاء. والكلمات التي بلا علامة صحيح منها 97.4%.

## ما لا يفعله

1. لا يغني عن الأصل. ارجع إلى صورة الصفحة قبل أن تقتبس.
2. لا يقرأ خط اليد قراءة يعتمد عليها.
3. تكثر أخطاؤه في الطباعة القديمة. في كتاب من سنة 1904 شك في كلمة من كل خمس.
4. لا يحفظ شكل الجداول، وقد يخطئ في ترتيب الأعمدة والحواشي.
5. هو للعربية، ولم نجربه في الفارسية والأردية.
6. تأخذ الصفحة نحو ثانيتين إلى أربع على معالج بثماني أنوية، ويستعمل حتى 2 غيغابايت من الذاكرة، وأقل من ذلك إن كانت ذاكرة الجهاز ضيقة.

للملفات التي فيها نص لكنه يخرج مكسورا استعمل [نسخ](https://github.com/bilarabiya/naskh).

## للمطورين

البناء، ثم الاختبارات:

</div>

```sh
cargo build --release
python -m pytest tests
```

<div dir="rtl">

تحتاج الاختبارات إلى `pytest` و `pillow` و `pypdfium2` و `pikepdf` وخط Noto Naskh Arabic. ويبني `release.sh` الملف المنشور داخل حاوية. والتصميم في `docs/design.md`.

## الرخصة

رخصة GPL 3 أو أحدث. وما تعلّمه من ويكي مصدر وويكيبيديا برخصة [المشاع الإبداعي، النسبة والترخيص بالمثل 4.0](https://creativecommons.org/licenses/by-sa/4.0/deed.ar). والمصادر في `SOURCES.md`، ورخص المكتبات في `NOTICES.txt`.

جزء من [بالعربية](https://github.com/bilarabiya).

</div>
