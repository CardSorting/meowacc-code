<!-- [LAYER: UI] -->
<!-- [DOC-VERSION: v2.1.0] -->
# HEAV3NS-MICRO — Bulut Vergisi Ödemeden Kendi Bilgisayarınızda Yapay Zekâyı Yönetin

<div align="center">

```text
██╗  ██╗███████╗ █████╗ ██╗   ██╗██████╗ ███╗   ██╗███████╗      ███╗   ███╗██╗ ██████╗██████╗  ██████╗
██║  ██║██╔════╝██╔══██╗██║   ██║╚════██╗████╗  ██║██╔════╝      ████╗ ████║██║██╔════╝██╔══██╗██╔═══██╗
███████║█████╗  ███████║██║   ██║ █████╔╝██╔██╗ ██║███████╗█████╗██╔████╔██║██║██║     ██████╔╝██║   ██║
██╔══██║██╔══╝  ██╔══██║╚██╗ ██╔╝ ╚═══██╗██║╚██╗██║╚════██║╚════╝██║╚██╔╝██║██║██║     ██╔══██╗██║   ██║
██║  ██║███████╗██║  ██║ ╚████╔╝ ██████╔╝██║ ╚████║███████║      ██║ ╚═╝ ██║██║╚██████╗██║  ██║╚██████╔╝
╚═╝  ╚═╝╚══════╝╚═╝  ╚═╝  ╚═══╝  ╚═════╝ ╚═╝  ╚═══╝╚══════╝      ╚═╝     ╚═╝╚═╝ ╚═════╝╚═╝  ╚═╝ ╚═════╝
```

### Yapay Zekâ Destekli Yazılım Mühendisliği İçin Yerel Cerrahi Kokpitiniz • VS Code ve CLI'da Sonsuza Dek `$0` • 0% Token Ek Ücreti

[![Sürüm](https://img.shields.io/badge/Release-v1.1.26-0969da.svg?style=flat-square)](../../Cargo.toml)
[![Doğrulanmış Testler](https://img.shields.io/badge/Verified_Tests-576_Passed-2ea44f.svg?style=flat-square)](#-gerçekte-hissettikleriniz-doğrulanmış-hız-ve-güvenlik)
[![Mimari](https://img.shields.io/badge/Architecture-97.01%25_Sovereign-22d3ee.svg?style=flat-square)](#-sürdürücüler-ve-katkıcılar-5-dakikada-temiz-mimari)
[![Token Ek Ücreti](https://img.shields.io/badge/Token_Markup-0%25_Forever-ec4899.svg?style=flat-square)](#-2-kapı-tek-motor-geliştiriciler-ekipler-ve-paydaşlar)
[![Lisans](https://img.shields.io/badge/License-Apache_2.0-blue.svg?style=flat-square)](../../LICENSE)

<p align="center">
  <b>Daha önce hiç yapay zekâ kodlama kokpiti kullanmadınız mı? Hemen buradan başlayın.</b><br/>
  <b>HEAV3NS-MICRO</b>, yapay zekânın projenizi okumasına, dosyalarınıza dokunmadan önce değişiklikleri kurşun kalemle taslak olarak önermesine, herhangi bir hatayı tek tıkla geri almasına ve hatta masaüstü uygulamalarını güvenle kullanmasına olanak tanır — üstelik <b>65+ yapay zekâ sağlayıcısı</b>, ücretsiz yerel modeller ve hâlihazırda ödeme yaptığınız <b>ChatGPT, Claude veya Gemini planınız</b> üzerinden doğrudan <b>kendi bilgisayarınızda</b>, <b>sonsuza dek 0% ek ücretle</b> çalışır.
</p>

<p align="center">
  <a href="../../README.md">English</a> ·
  <a href="README.zh-CN.md">简体中文</a> ·
  <a href="README.ja-JP.md">日本語</a> ·
  <a href="README.vi.md">Tiếng Việt</a> ·
  <a href="README.id.md">Bahasa Indonesia</a> ·
  <a href="README.ko-KR.md">한국어</a> ·
  <a href="README.es-419.md">Español</a> ·
  <a href="README.pt-BR.md">Português</a> ·
  <a href="README.ru.md">Русский</a> ·
  <a href="README.uk.md">Українська</a> ·
  <a href="README.fr.md">Français</a> ·
  <a href="README.de.md">Deutsch</a> ·
  <a href="README.zh-TW.md">繁體中文</a> ·
  <a href="README.hi.md">हिन्दी</a> ·
  <a href="README.tr.md">Türkçe</a> ·
  <a href="README.it.md">Italiano</a> ·
  <a href="README.pl.md">Polski</a> ·
  <a href="README.ar.md">العربية</a> ·
  <a href="README.ca.md">Català</a>
</p>

</div>

---

## 🧭 Buraya Ne İçin Geldiyseniz Oradan Başlayın

Bu sayfayı bir kullanım kılavuzu gibi baştan sona okumanıza gerek yok. Şu an sizin için ne önemliyse doğrudan oraya atlayın:

| Kimsiniz / Ne İstiyorsunuz? | Doğrudan Buraya Gidin | Gereken Süre |
| :--- | :--- | :---: |
| **Yapay zekâ kodlama ajanlarında tamamen yenisiniz** — *"Bunun ne yaptığını sade bir dille anlat."* | [Neden Bunu İnşa Ettik (Misyon ve Umut)](#-misyonumuz-ve-umudumuz-bu-proje-neden-var) → [5 Canlı Animasyonu İzleyin](#-60-saniyede-nasıl-çalıştığını-görün-teknik-terim-yok) | 2 dk |
| **Geliştiricisiniz** — *"API anahtarı olmadan ücretsiz deneyeyim ve rakiplerle nasıl karşılaştırıldığını göreyim."* | [30 Saniyede Deneyin](#-30-saniyede-deneyin-api-anahtarı-gerekmez) · [Sektör Standartları ve Stratejimiz](#-günümüz-sektör-standartları-ve-stratejimiz) | 1 dk |
| **Kurucu, Yönetici veya Paydaşsınız** — *"Bana fiyatlandırma hesabını, güvenliği ve yol haritasını göster."* | [2 Kapı, Tek Motor](#-2-kapı-tek-motor-geliştiriciler-ekipler-ve-paydaşlar) · [Kilometre Taşları ve 4 Ufuklu Yol Haritası](#-tamamlanan-kilometre-taşları-ve-önümüzdeki-dört-ufuk) | 3 dk |
| **Proje Sürdürücüsü veya Katkıcısınız** — *"Kod tabanının nasıl temiz kaldığını ve testlerin nasıl çalıştırıldığını göster."* | [Sürdürücüler İçin 5 Dakikalık Laboratuvar](#-sürdürücüler-ve-katkıcılar-5-dakikada-temiz-mimari) · [Doğrulanmış Hız ve Güvenlik](#-gerçekte-hissettikleriniz-doğrulanmış-hız-ve-güvenlik) | 5 dk |

---

## 🎯 Misyonumuz ve Umudumuz: Bu Proje Neden Var?

> [!IMPORTANT]
> **Misyonumuz:** Her geliştiriciye, ekibe ve açık kaynak sürdürücüsüne otonom yazılım mühendisliği için **hızlı, sakin, geri alınabilir ve tamamen kullanıcıya ait bir kokpit** sunmak — doğrudan kendi donanımınızda çalışan, **sıfır tarayıcı yükü**, **sıfır token ek ücreti** ve **direksiyonun başında her zaman insan muhakemesi** ile.

### Bugün Herkesin Hissettiği Sorun

Yapay zekâ modelleri tarihsel bir eşiği aştı: artık tüm depoları okuyabiliyor, yeni özellikler yazabiliyor, hataları düzeltebiliyor, testleri çalıştırabiliyor ve gerçek uygulamalarda saniyeler içinde tıklama yapabiliyorlar.

Yine de çoğu yapay zekâ kodlama aracı sizi hâlâ rahatsız edici bir ödünleşime zorluyor:
- Değişiklikleri satır satır takip etmenizi isterken gigabaytlarca RAM tüketen **ağır tarayıcı sekmeleri**.
- **Çifte faturalandırma:** Hâlihazırda ödediğiniz ChatGPT, Claude veya API planının *üzerine*, bir editör sarmalayıcısı için koltuk başına aylık `$20–$49` ödemek — çoğu zaman gizli token ek ücretleriyle birlikte.
- **Sessiz endişe:** Yapay zekânın bir sonraki komutunun kaydedilmemiş bir dosyanın üzerine yazıp yazmayacağını, yanlışlıkla girdiği bir döngüde `$40` yakıp yakmayacağını, ekranınızda yanlış düğmeye basıp basmayacağını veya `.env` gizli bilgilerinizi okuyup okumayacağını merak etmek.

### Bu Projenin Neye Dönüşmesini Umuyoruz?

**`HEAV3NS-MICRO`** basit bir inançla inşa edildi: **yazılım zekâsı, kiralık bir bulut aracısına değil, yazılımı inşa eden insanlara ait olmalıdır.**

Bu platformun şu özelliklere sahip daha sakin, ustalığa dayalı bir üretim çağının önünü açmasını umuyoruz:
1. **Ana üssünüz kendi bilgisayarınızdır.** Saf Rust ve yerel macOS Swift/AppKit ile derlenen her şey kendi donanımınızda yerel olarak çalışır — hızlı, sessiz ve yerel yapay zekâ modelleriyle **%100 çevrimdışı** bile çalışabilir.
2. **Cesur görev devri tamamen güvenli hissettirir.** Her düzenleme diske yazılmadan önce kurşun kalemle taslak olarak başlar, her adımda tek tıkla geri yükleme noktası bulunur (Git dışında bile) ve bir yapay zekâ hatası ile özel verileriniz arasında beş fiziksel güvenlik kilidi durur.
3. **Harika araçlar sizi kilitlemek yerine ustalığınızı katlar.** VS Code içinde veya terminalinizde (`MEOWACC-VS` Classic) sonsuza dek ücretsiz başlayın, **65+ sağlayıcıdan** herhangi birini veya mevcut yapay zekâ aboneliklerinizi **0% ek ücretle** bağlayın ve yalnızca çoklu pencere hızı ile paralel sürüler istediğinizde yerel Mac kokpitine geçin.

![İki Kapı, Tek Egemen Motor — Classic (VS Code'da $0) ve Native Mac ($8/mo) 65+ sağlayıcı üzerinden 0% ek ücretle HEAV3NS-MICRO Rust çekirdeğinde birleşiyor](../visuals/heav3ns_two_doors_cockpit_hero_v1.jpg)

---

## 🎬 60 Saniyede Nasıl Çalıştığını Görün (Teknik Terim Yok)

Daha önce hiç otonom kodlama ajanı kullanmadıysanız teknik moda sözcükleri unutun. `HEAV3NS-MICRO`'nun yaptığı her şey, aşağıda hareket hâlinde görebileceğiniz **beş günlük güvenlik ve hız fikrine** dayanır.

![Cerrahi Kokpit Çalışma Döngüsü — Seatbelt Koruması Altında 5 Kademeli Yetki Kadranı, SHA-256 Geri Sarma Kaseti ve 4 Bölmeli Sürü](../visuals/heav3ns_surgical_cockpit_story_v1.jpg)

### 1. Önce Kurşun Kalemle Çizin. Her Şeyi Tek Tıkla Geri Alın.
**Bugün olan:** Çoğu yapay zekâ aracı doğrudan gerçek dosyalarınızın üzerine yazar. Karmaşık bir klasörde (veya Git bulunmayan bir klasörde) bir şeyler ters giderse hasarı ayıklamak size kalır.
**Burada olan:** Yapay zekâya ne kadar özgürlük tanınacağını siz seçersiniz (`Yalnızca Bak`, `Önce Sor`, `Düzenlemeleri Önizle` veya `Otomatik Pilot`). Değişiklikler önce bir **kurşun kalem önizleme sayfasında** taslak olarak hazırlanır; böylece kaydetmeden önce farkı (`diff`) inceleyebilirsiniz — otomatik **Zaman Makinesi anlık görüntüsü** ise hem dosyaları hem de konuşma durumunu tek tıkla geri sarmanızı sağlar.

![Önce Kurşun Kalemle Çiz ve Tek Tıkla Geri Al Animasyonu](../visuals/01_pencil_first_instant_undo_v2.0.0.gif)

### 2. Hızlı Görevler Asla Yavaş Olanların Arkasında Beklemez (`3.65×` Daha Hızlı)
**Bugün olan:** Basit ajanlar adımları tek şeritli bir trafik sıkışıklığı gibi sırayla çalıştırır — üç hızlı dosya okuma işlemi tek bir yavaş düzenlemenin arkasında takılı kalır. Daha kötüsü, paralel botlar aynı dosyayı aynı anda düzenleyip bozabilir.
**Burada olan:** Salt okunur görevler **paralel ekspres şeritlerden** hızla geçerken dosya düzenlemeleri **tek bir kilitli yazma şeridinde** düzenli biçimde sıraya girer — canlı çok adımlı kıyaslamamızı `190 ms` süresinden `52 ms` süresine düşürerek (**`3.65×` daha hızlı**) sıfır dosya çakışması sağlar.

![Hızlı Görevler Yavaş Olanların Arkasında Beklemez Animasyonu](../visuals/02_fast_lanes_no_traffic_jam_v2.0.0.gif)

### 3. Tıklamadan Önce İki Kez Bakın — Direksiyon Her Zaman Sizde Olsun
**Bugün olan:** Tipik ekran otomasyonu betikleri `~8.5 s` süren ağır ekran görüntüleri alır, eski koordinatlara körlemesine tıklar (yanlışlıkla açılır pencerelere basar) veya kendi farenizin kontrolü için sizinle yarışır.
**Burada olan:** Yerel macOS ekran görüşü canlı kullanıcı arayüzü yapısını **`13.45 ms`** içinde okur, tıklamadan *önce* bir düğmenin açılır pencere tarafından kapatılıp kapatılmadığını kontrol eder, tıklamadan *sonra* düğmenin durumunun gerçekten değiştiğini doğrular ve **farenize ya da klavyenize dokunduğunuz anda duraklar**.

![Tıklamadan Önce İki Kez Bak ve Direksiyonu Elinde Tut Animasyonu](../visuals/03_look_twice_keep_the_wheel_v2.0.0.gif)

### 4. Aynı Bağlam İçin Asla İki Kez Ödemeyin — Görev Ortasında Asla Çökmeyin
**Bugün olan:** Uzun görevlerde yapay zekâ araçları her turda sayfalarca eski geçmişi yeniden gönderir — token faturalarını fırlatır (`$47` harcama) — ve bir API hız sınırına takıldığında ya da kredisi bittiğinde tamamen çöker.
**Burada olan:** Akıllı **bellek yer imleri** önceki bağlamı önbellekte tutar (modellenmiş çok adımlı ekran ajanı maliyetini **`-94%`** oranında düşürür). Ölçümlü bir API görev ortasında limite takılırsa, otomatik anahtar sistemi görevi sorunsuzca **`$0` mevcut ChatGPT/Claude aboneliğinize** veya **yerel Ollama**'ya yönlendirir; böylece göreviniz tek bir cümle bile kaybetmeden tamamlanır.

![Aynı Bağlam İçin İki Kez Ödeme ve Görev Ortasında Çökme Animasyonu](../visuals/04_bookmark_memory_zero_crash_switch_v2.0.0.gif)

### 5. Beş Bağımsız Güvenlik Kilidi Bilgisayarınızı Korur
**Bugün olan:** Birçok ajan aracı, eline sınırsız bir terminal verirken yapay zekâdan veritabanlarını silmemesini veya `.env` parolalarınızı okumamasını yalnızca *kibarca rica eder*.
**Burada olan:** Yapay zekâ kötü bir tahminde bulunsa bile, **Rust ve macOS tarafından zorunlu kılınan beş bağımsız kilit** bunu anında engeller (gizli yönlendirmeleri, üretim/veritabanı silme işlemlerini, sanal alan kaçışlarını, gizli bilgi sızıntılarını ve kontrolden çıkan döngüleri durdurur); **Duraklat / Durdur / Geri Al** kontrolleriniz ise her zaman anlık (`0 ms`) kalır.

![Beş Bağımsız Güvenlik Kilidi Bilgisayarınızı Korur Animasyonu](../visuals/05_five_safety_locks_your_computer_v2.0.0.gif)

### 🧠 Akılda Tutulacak Beş Basit Söz

1. **Siz onaylamadan hiçbir şey diske dokunmaz** — kurşun kalemle önizleyin, güvenle kaydedin, istediğiniz zaman geri alın.
2. **Hızlı okumalar, kilitli yazmalar** — yarış durumu olmadan paralel hız.
3. **Sonsuza dek sıfır token ek ücreti** — **65+ yapay zekâ sağlayıcısından** herhangi birini, ücretsiz yerel modelleri veya mevcut planlarınızı kullanın.
4. **İmlecin sahibi her zaman sizsiniz** — ekran otomasyonu iki kez kontrol eder ve siz hareket ettiğiniz anda kontrolü size bırakır.
5. **Kibar istemler değil, gerçek işletim sistemi korkulukları** — güvenlik, derlenmiş Rust ve macOS Seatbelt ile zorunlu kılınır.

<details>
<summary>📖 <b>Kaputun altında her mekanizmanın adının ne olduğunu merak ediyor musunuz? (İsteğe Bağlı Teknik Sözlük)</b></summary>
<br/>

| Sade Dilde Kavram | Kod Tabanındaki Adı | Nerede Bulunur? |
| :--- | :--- | :--- |
| **Kontrol Kadranınız (`Shift+Tab`)** | `ExecutionPosture` (`Plan`, `Ask`, `AcceptEdits`, `AutoReview`, `FullAccess`) | [`src/domain/`](../../src/domain/) |
| **Kurşun Kalem Önizleme Sayfası (`/vfs`, `/diff`)** | `SessionVfs` (`/commit` öncesi taban karma kontrolüne sahip RAM katmanı) | [`src/infrastructure/`](../../src/infrastructure/) |
| **Zaman Makinesi Geri Alma (`/undo`, `/restore`)** | `REWIND` (`WorkspaceSnapshotCas` SHA-256 kasası + 16-MiB `ArenaAllocator`) | [`src/infrastructure/`](../../src/infrastructure/) |
| **Düzenleme Öncesi Yapısal Görüş** | `SPIDER` (kod AST'leri, içe aktarma kuralları, arayüz düzeni ve açılır pencere algılama) | [`src/plumbing/`](../../src/plumbing/) |
| **Uzun Süreli Kas Hafızası ve Hızlı Kuyruk** | `BROCCOLI` (kalibre edilmiş iş akışı belleği + 4 öbekli dayanıklı `BroccoliJobQueue`) | [`src/infrastructure/`](../../src/infrastructure/) |
| **Tıklamadan Önce ve Sonra İki Kez Bak** | `Wrapper A` (tıklama alanı/kapanma/masaüstü kirası) + `Wrapper B` (durum farkı kanıtı) | [`src/core/`](../../src/core/) |
| **Üretim ve Yıkıcı Komut Koruması** | `TITAN-FIREWALL` + macOS `sandbox-exec` Seatbelt + `Policy::none()` HTTP | [`src/plumbing/`](../../src/plumbing/) |
| **Yer İmli Bağlam ve `$0` Yedek Anahtarı** | 4 Kesme Noktalı Kayan KV Önbelleği + Histerezis Katlama + Yetkilendirme Planı Yedeklemesi | [`src/infrastructure/`](../../src/infrastructure/) |
| **Temiz 5 Katmanlı Klasör Kuralları** | 5 Bölgeli Joyzoning (`PLUMBING → DOMAIN ← INFRASTRUCTURE ← CORE ← UI`) | [`src/`](../../src/) |

</details>

---

## 🌍 Günümüz Sektör Standartları ve Stratejimiz

Neden başka bir tarayıcı eklentisi veya bulut sarmalayıcısı çıkarmak yerine Rust ve Swift ile sıfırdan yeni bir motor inşa ettik? Çünkü **altta yatan strateji deneyimlediğiniz her şeyi değiştirir — hız, fiyat, gizlilik ve güvenilirlik.**

![Bulut Sarmalayıcıları vs. Kendi İşlemciniz — Şişkin ve bulut vergili tarayıcı yığınlarının yerel Rust ve Apple Silicon kokpitiyle karşılaştırması](../visuals/heav3ns_industry_comparison_v2.0.0.jpg)

### Ürün ve Mühendislik Stratejimizin Karşılaştırması

| Günlük Soru | Tipik Sektör Standardı *(Koltuk Başı Electron IDE'ler ve Bulut Ajan VM'leri)* | `HEAV3NS-MICRO`'daki Stratejimiz | Sizin İçin Ne Değişir? |
| :--- | :--- | :--- | :--- |
| **Nerede çalışır?** | Ağır Electron/Chromium editörü veya kiralık uzak bulut sanal makineleri | Kendi makinenizde **saf Rust motoru + yerel macOS Swift/AppKit kokpiti** | Anında açılış, sıfır tarayıcı RAM şişkinliği, yerel modellerle çevrimdışı çalışma |
| **Nasıl ödeme yaparsınız?** | Koltuk başına aylık `$20–$49` artı belirsiz kredi limitleri veya token ek ücretleri | **`$0` Classic sonsuza dek** (VS Code + CLI), **`$8/mo` Native Mac**, **15 koltuk için sabit `$39/mo`**, **0% token ek ücreti** | Mevcut yapay zekâ aboneliklerinizi korursunuz; stüdyolar yılda **`$6,552`** tutarına kadar tasarruf eder |
| **Yapay zekâ bir dosyayı bozarsa ne olur?** | Doğrudan diske yazar; `git checkout` komutuna güvenir (kirli veya Git olmayan klasörlerde karmaşıktır) | **Kurşun kalem önizlemesi (`SessionVfs`) + `O(1)` SHA-256 Zaman Makinesi anlık görüntüleri (`REWIND`)** | Diske yazmadan önce farkları inceleyin ve her yerde temiz biçimde geri alın |
| **Uzun görevlerde ne olur?** | Her turda şişkin geçmişi yeniden gönderir (`$47` uçurumu); `402`/`429` limitlerinde çöker | **4 kesme noktalı bellek yer imleri + histerezis katlama + tur ortası `$0` yedek geçişi** | Modellenmiş **`-94%`** çok adımlı CUA token harcaması ve görev ortasında sıfır çökme |
| **Düğmelere nasıl tıklar?** | Farenizle yarışan, kör koordinatlara ateş eden yavaş `~8.5 s` betikler | **`13.45 ms` yerel macOS ekran görüşü + çift kontrollü doğrulama + anında insana devir** | **`~600×` daha hızlı** ekran okuma ve sıfır kör tıklama döngüsü |
| **Makineniz nasıl korunur?** | Açık kabuk erişimiyle birlikte sistem istemi uyarıları ("lütfen `rm -rf` çalıştırma") | **Rust ve macOS'ta 5 fiziksel kilit**: Seatbelt sanal alanı, `TITAN`, yönlendirmesiz HTTP, gizli bilgi temizleme, `--local-only` hava boşluğu | Güvenlik asla bir yapay zekâ modelinin kibar davranmasını ummaya bağlı değildir |

---

## 💼 2 Kapı, Tek Motor: Geliştiriciler, Ekipler ve Paydaşlar

Harika geliştirici araçlarının sizden tek bir kuruş istemeden **önce** güveninizi kazanması gerektiğine ve çalışmanızı asla rehin almamasına inanıyoruz. Hem ücretsiz Classic arayüzümüz hem de zanaatla finanse edilen Native Mac kokpitimiz **birebir aynı `HEAV3NS-MICRO` Rust motorunu** çalıştırır; geçmişinizin, geri alma anlık görüntülerinizin ve anahtarlarınızın %100'ünü paylaşır.

| Plan | Arayüz | Fiyat | Neler Elde Edersiniz? |
| :--- | :--- | :---: | :--- |
| **`Classic` (`MEOWACC-VS`)** | VS Code Eklentisi + Açık CLI | **`$0` sonsuza dek** | Tam `HEAV3NS-MICRO` Rust motoru, kurşun kalem taslağı `/diff`, anında `REWIND` geri alma, yapısal güvenlik kontrolleri, yerleşik ücretsiz modeller, 65+ sağlayıcıda **0% ek ücret**. |
| **`Native` (`MEOWACC` Mac)** | İmzalı Swift/AppKit macOS Kokpiti | **`$8/mo` yıllık** (`$10/mo` aylık) | Classic'teki her şey + yerel macOS hızı (sıfır Electron), 4 eşzamanlı çalışma alanı Pod'u, paralel **Ajan Sürüleri**, **Otomatik İnceleme**, **Bilgisayar Kullanımı**, Sparkle güncellemeleri. |
| **`Small Studio`** | Sabit Kuruluş Lisansı (15 koltuğa kadar) | **`$39/mo` yıllık** (`$49/mo` aylık) | Tüm ekibiniz için Native Mac kokpiti (tavanda koltuk başına **`$2.60`**), paylaşılan Sürü Radarı, Uzman Ekipler, harcama gözlemlenebilirliği ve denetim paketleri. |
| **`Enterprise`** | Kuruluş Çapında Yerel (250 koltuğa kadar) | **`$249/mo` yıllık** (`$299/mo` aylık) | Small Studio'daki her şey (tavanda koltuk başına **`$1.00`**), hava boşluklu `--local-only` yönetişim, salt okunur Finans denetçi koltukları ve öncelikli SLA. |

### Fiyat Neden Bu Kadar Düşük? (Şeffaf Zanaat Ekonomisi)

Çoğu yapay zekâ IDE'si bulut sanal makineleri kiraladığı veya risk sermayesi yakımını karşıladığı için koltuk başına aylık `$20–$49` ücret alır. **`HEAV3NS-MICRO` kendi donanımınızda çalıştığı** ve tokenlarınızı asla yeniden satmadığı için (`$0` bulut VM maliyeti, `$0` token satışı), **`$8/mo` yıllık (`$10/mo` aylık)** abonelik doğrudan Apple Developer noter onayını, 65 sağlayıcının bakımını ve bağımsız sıfır şişkinlik mühendisliğini finanse eder.

| Kimsiniz? | `HEAV3NS` İle Aylık Yığın | Tipik Koltuk Başı Yapay Zekâ IDE Yığını | Her Yıl Tasarrufunuz |
| :--- | :--- | :--- | :---: |
| **VS Code / CLI'da Bireysel Geliştirici** | **`$20/ay`** *(Yapay zekâ planınız `$20` + Classic **`$0`**)* | `$40/ay` *(Yapay zekâ planı `$20` + IDE `$20`)* | **`$240 / yıl`** |
| **Native Mac'te Bireysel Pilot** | **`$28/ay`** *(Yapay zekâ planınız `$20` + Native **`$8/mo`**)* | `$40/ay` *(Yapay zekâ planı `$20` + IDE/Bulut VM `$20`)* | **`$144 / yıl`** |
| **5 Kişilik Startup Ekibi** | **`$39/mo`** *(Small Studio sabit · koltuk başı `$7.80`)* | `$195/ay` *(`5 × $39/koltuk/ay`)* | **`$1,872 / yıl`** |
| **15 Kişilik Ürün Stüdyosu** | **`$39/mo`** *(Small Studio sabit · koltuk başı `$2.60`)* | `$585/ay` *(`15 × $39/koltuk/ay`)* | **`$6,552 / yıl`** |

---

## 🗺️ Tamamlanan Kilometre Taşları ve Önümüzdeki Dört Ufuk

Önce doğrulanabilir mühendislik temellerini teslim ediyor — ardından geliştiricilerin, sürdürücülerin ve paydaşların **bugün** nelerin çalıştığını ve bu platformun **sıradaki hedefini** tam olarak bilmesi için uzun vadeli vizyonumuzu açıkça paylaşıyoruz (ayrıntılı kontrol listesi için [`ROADMAP.md`](../../ROADMAP.md)).

![Bugün Teslim Edilenlerden Önümüzdeki Dört Ufuğa — Gelecekteki dört ufuk kapısından yükselen beş doğrulanmış temel kilometre taşı](../visuals/heav3ns_mission_horizons_v2.0.0.jpg)

### Bugün Hâlihazırda Yayınlanan ve Doğrulananlar (`v0.1.0` → `v1.1.26`)

| Kilometre Taşı | Durum | Kullanıcılar İçin Neler Sundu? |
| :--- | :---: | :--- |
| **1. Güvenli Geri Alma ve Geri Çevrilebilir Çekirdek** | ✅ Yayında | Saf Rust çalışma zamanı, 5 kademeli `Shift+Tab` otonomi kadranı, kurşun kalem taslağı `/vfs` önizlemeleri, `O(1)` SHA-256 `REWIND` geri alma ve anahtarsız çevrimdışı doğrulama (`--flight`). |
| **2. 0% Ek Ücretle 65+ Yapay Zekâ Modeli** | ✅ Yayında | OpenAI, Anthropic, Google Gemini, DeepSeek, Groq, OpenRouter, yerel Ollama/vLLM ve saf Rust ChatGPT OAuth PKCE için doğrudan destek — sıfır aracı vergisi. |
| **3. Hızlı Sürüler ve Dayanıklı Kuyruklar** | ✅ Yayında | Paralel okuma / çitli yazma zamanlaması (`3.65×` daha hızlı DAG'lar), dayanıklı 4 öbekli öncelik kuyruğu (`66,805` iş/sn), çökmeye dayanıklı CRC32 günlükleri ve 5 halkalı güvenlik yalıtımı. |
| **4. Native Mac Kokpiti ve Hızlı Görüş** | ✅ Yayında | İmzalı Swift/AppKit masaüstü uygulaması (`172` yerel Swift dosyası), Çoklu Bot Stüdyosu, `13.45 ms` yerel macOS ekran görüşü, süreçler arası masaüstü kiraları ve anında İnsan Devralma. |
| **5. Akıllı Maliyet Koruması ve MCP (`v1.1.26`)** | ✅ Yayında | 4 kesme noktalı KV bellek yer imleri, histerezis katlama (`-94%` modellenmiş CUA maliyeti), tur ortası `$0` yedek devreye alma, acil durum taşma kendini onarma ve **29 yerel MCP aracı**. |

### Önümüzdeki Dört Ufuk (Uzun Vadeli Yol Haritamız)

| Ufuk | Hedef | Sırada Ne İnşa Ediyoruz ve Neden Önemli? |
| :--- | :---: | :--- |
| **Ufuk I — Gerçek Zamanlı 60 Hz Ekran Görüşü** | `v0.2.0` | Sıfır kopyalı macOS `ScreenCaptureKit` çerçeve arabelleklerine ve donanımsal optik glif konumlandırmaya (`< 16.6 ms` tam ekran algıdan eyleme) doğrudan bağlanın; ayrıca herhangi bir aracın veya editörün takılıp çalışabilmesi için tam çift yönlü MCP federasyonu ekleyin. |
| **Ufuk II — Zaman Yolculuğu Çatalları ve Koddan Piksele İzleme** | `v0.3.0` | Ekranınızdaki her tıklanabilir düğmeyi doğrudan onu çizen kaynak kod satırına bağlayın — ve paralel ajanların **3 yalıtılmış zaman yolculuğu evreni çatallamasına**, rakip düzeltmeleri eşzamanlı test etmesine ve yalnızca doğrulanmış kazananı birleştirmesine olanak tanıyın. |
| **Ufuk III — Kendi Kendini Eğiten Beceriler ve Kırmızı-Mavi Doğrulama** | `v0.4.0` | Bir ajanın çözdüğü her zorlu engeli, projeleriniz arasında paylaşılan otomatik test edilmiş ve güvenlik taramasından geçmiş yeniden kullanılabilir bir beceriye dönüştürün — ve hiçbir şey kaydedilmeden önce her kod yazan ajanı bağımsız bir saldırgan test uzmanıyla eşleştirin. |
| **Ufuk IV — Hibrit Yerel + Öncü Zekâ** | `v1.0.0` | Mac'inizin kendi Apple Silicon Neural Engine biriminde anlık algılama, güvenlik konumlandırması ve hızlı kontrolleri `$0` maliyetle çalıştırırken öncü modelleri derin mimari atılımlara ayırın — her kod tabanını sürekli olarak sağlıklı ve egemen tutun. |

---

## 📊 Gerçekte Hissettikleriniz: Doğrulanmış Hız ve Güvenlik

Pazarlama iddialarına güvenmenizi istemek yerine, aşağıdaki her tekil sayı **sıfır API anahtarıyla** yerleşik komutlar kullanılarak **doğrudan standart bir dizüstü bilgisayarda ölçülmüştür**:

![Gerçekte Hissettikleriniz — Dizüstü Bilgisayarınızda Doğrulandı: 3.65x daha hızlı paralel çalışma, 13.45 ms yerel ekran görüşü, 65+ sağlayıcıda 0% ek ücret ve 576/576 doğrulanmış test](../visuals/heav3ns_verified_speed_safety_v2.0.0.jpg)

| Gündelik Hayatta Hissettikleriniz | Doğrulanmış Ölçüm (`v1.1.26`) | Kendiniz Nasıl Doğrularsınız? |
| :--- | :--- | :--- |
| **Seri çok adımlı iş akışları** | %100 geçerli denetim zinciriyle **`52 ms` vs `190 ms` (`3.65×` daha hızlı)** | `heav3ns-micro work-bench --items 6` |
| **Anında sayılabilecek ekran görüşü** | **`13.45 ms` kararlı AX gözlemi** (`~8.5 s` betiklere kıyasla `0.06 ms` ön pencere kontrolü) | Yerel macOS CUA köprüsünde yerleşiktir |
| **Görünmez güvenlik yükü** | **`5.49M` bütçe kontrolü/sn** · **`66,805` kuyruk işi/sn** · **`14,095` dayanıklı günlük çerçevesi/sn** | `heav3ns-micro queue-bench && heav3ns-micro resilience-bench` |
| **Kaya gibi sağlam güvenilirlik** | **`576` geçen Rust testi (`0` başarısız)** · **`5/5` çevrimdışı uçuş kontrolü** | `cargo test --lib --quiet && heav3ns-micro --flight` |
| **Sıfır mimari çürüme** | `797` dosya genelinde **`97.01%` Egemen Kararlılık · `100.0%` Lekesiz** (`0` döngü) | Mimari denetleyicimiz tarafından sürekli doğrulanır |

---

## 🚀 30 Saniyede Deneyin (API Anahtarı Gerekmez)

### 1. 10 Saniyede Kurun

| Nasıl Kurmak İstiyorsunuz? | Komut | En Uygun Olduğu Durum |
| :--- | :--- | :--- |
| **Tek Satırlık Kurucu** | `curl -fsSL https://raw.githubusercontent.com/CardSorting/HEAV3NS-MICRO/main/bin/install.sh \| sh` | En hızlı kurulum (`--app` Mac uygulamasını da kurar) |
| **Homebrew (macOS)** | `brew install --cask` [`packaging/homebrew/heav3ns-code.rb`](../../packaging/homebrew/heav3ns-code.rb) | Yönetilen macOS güncellemeleri ve temiz kaldırma |
| **Mac Uygulaması Derle (DMG)** | `npm run release:dmg` → [`bin/release-app.mjs`](../../bin/release-app.mjs) | İmzalı yerel Swift/AppKit masaüstü derlemesi |
| **Cargo (Kaynaktan)** | `cargo install --path .` | Rust geliştiricileri, Linux ve katkıcılar |

### 2. İlk 3 Komutunuz

| Adım | Hedef | Komut | Ne Olur? |
| :---: | :--- | :--- | :--- |
| **1** | **Anahtarsız test sürüşüne çıkın** | `heav3ns-micro demo` | Güvenli kurşun kalem taslakları, `/diff` ve anında `/undo` adımlarını gösterir — hesap veya API anahtarı gerekmez |
| **2** | **İstediğiniz yapay zekâyı bağlayın** | `heav3ns-micro init` | **65+ sağlayıcı**, yerel Ollama (`$0`) arasından seçim yapın veya ChatGPT planınızla giriş yapın |
| **3** | **Kokpitinizi açın** | `heav3ns-micro` *(veya `cd native && swift run`)* | Etkileşimli terminal kokpitini veya yerel macOS AppKit uygulamasını başlatır |

### 3. Kendi Hızınızda Büyüyün (4 Aşamalı Benimseme Merdiveni)

```mermaid
flowchart LR
  S1["1. Çevrimdışı Deneyin (demo · --flight)"] --> S2["2. Yalnızca Bakın (Shift+Tab -> Plan · /context)"]
  S2 --> S3["3. Önizleyin ve Geri Alın (/vfs · /diff · /commit · /undo)"]
  S3 --> S4["4. Sürüler ve Ekran Kontrolü (/legion · /spatial · mcp)"]
```

| Şunu Yapmak İstediğinizde… | Basın veya Yazın | Bunu Şöyle Düşünün… |
| :--- | :--- | :--- |
| **Yapay zekânın özgürlük düzeyini değiştirin** | `Shift+Tab` veya `/mode` | 5 kademeli bir güvenlik kısma düğmesini çevirmek |
| **Göndermeden önce tam token kullanımını görün** | `/context` veya `heav3ns-micro preview-request` | Kalkıştan önce yakıt göstergesini kontrol etmek |
| **Kaydetmeden önce taslak düzenlemeleri inceleyin** | `/vfs`, `/diff`, `/commit` | Mürekkeplemeden önce kurşun kalem eskizinizi kontrol etmek |
| **Bir turu anında geri alın** | `/undo` veya `/restore` | Zaman makinesi geri sarma düğmesine basmak |
| **Sohbet ortasında yapay zekâ modellerini değiştirin** | `/models` veya `heav3ns-micro providers` | Uçuş ortasında %0 ek ücretle motor değiştirmek |
| **Paralel yardımcılar veya masaüstü kontrolü çalıştırın** | `/legion`, `/spatial`, `heav3ns-micro mcp` | Uzman bir ekip veya eldivenli eller görevlendirmek |
| **Sistem sağlığını kontrol edin ve disk alanı açın** | `heav3ns-micro doctor` · `heav3ns-micro sweep --dry-run` | 1 saniyelik uçuş öncesi kontrolü çalıştırmak |

---

## 🧰 Sürdürücüler ve Katkıcılar: 5 Dakikada Temiz Mimari

İster motorun nasıl çalıştığını denetlemek ister ilk PR'ınızı göndermek isteyin, kod tabanı (`552` Rust modülü + `172` Swift modülü) her istasyonun tek bir net işi olduğu ve asla başka bir istasyonun şeridine girmediği **iyi yönetilen bir mutfak** gibi düzenlenmiştir:

```mermaid
flowchart TD
    UI["Yemek Salonu · src/ui/ (50 Rust) & native/ (172 Swift) — CLI, Yerel Mac Uygulaması, Stdio ve MCP"]
    CORE["Baş Aşçı · src/core/ (180 Rust) — Tur Döngüsü, Dalga Cephesi Zamanlayıcı, Yedekleme, Sürüler ve CUA"]
    DOMAIN["Tarif Kitabı · src/domain/ (140 Rust) — Saf Kurallar, Tipler ve Arayüz Portları (0% Disk/Ağ G/Ç)"]
    INFRA["Ocak ve Kiler · src/infrastructure/ (106 Rust) — HTTP, OAuth, Geri Alma Kasası, Kuyruk WAL ve macOS IPC"]
    PLUMBING["Bıçaklar ve Hazırlık · src/plumbing/ (74 Rust) — Durumsuz Ayrıştırıcılar, Matematik, Seatbelt ve Güvenlik Kuralları"]

    UI -->|"komutlar ve kullanıcı niyeti"| CORE
    CORE -->|"saf sözleşmeleri orkestre eder"| DOMAIN
    INFRA -->|"alan portlarını uygular"| DOMAIN
    CORE --> PLUMBING
    INFRA --> PLUMBING
```

### 10 Saniyelik "Kodum Nereye Gider?" Haritası

```mermaid
flowchart LR
    New["Yeni Kod veya Düzeltme"] --> Q1{"Saf matematik, ayrıştırıcı<br/>veya güvenlik kuralı mı?"}
    Q1 -- "Evet" --> P["src/plumbing/<br/>(durumsuz, 0 yukarı içe aktarım)"]
    Q1 -- "Hayır" --> Q2{"Saf veri tipi veya<br/>arayüz sözleşmesi (%0 G/Ç) mi?"}
    Q2 -- "Evet" --> D["src/domain/<br/>(dosya başına <= 3 struct)"]
    Q2 -- "Hayır" --> Q3{"Disk, HTTP, OAuth,<br/>WAL veya macOS IPC mi?"}
    Q3 -- "Evet" --> I["src/infrastructure/<br/>(alan portunu uygular)"]
    Q3 -- "Hayır" --> Q4{"İş akışı, önbellek,<br/>yedekleme veya sürü mantığı mı?"}
    Q4 -- "Evet" --> C["src/core/<br/>(alan portları üzerinden konuşur)"]
    Q4 -- "Hayır" --> U["src/ui/ veya native/<br/>(CLI · MCP · Mac Uygulaması)"]
```

### 5 Uygulamalı Anahtarsız Alıştırma (Her Garantiyi Yerel Olarak Doğrulayın)

| # | Neyi Kanıtlayacaksınız? | Çalıştırılacak Komut | Ne Göreceksiniz? |
| :---: | :--- | :--- | :--- |
| **1** | **Çevrimdışı uçtan uca güvenilirlik** | `heav3ns-micro --flight` | `5/5 PASS (100%)`: çok adımlı düzenlemeler, hatalı argüman kendini onarma, yeniden deneme ve iptal |
| **2** | **Güvenli kurşun kalem taslağı ve anında geri alma** | `heav3ns-micro demo` | Sıfır API anahtarıyla araçlar, `/diff` ve geri alma için rehberli etkileşimli tur |
| **3** | **3.65× paralel hız + denetim güvenliği** | `heav3ns-micro work-bench --items 6` | `190 ms` bekleme hattına karşı `52 ms` dalga cephesi + hata kurtarma (`auditChainHealthy: true`) |
| **4** | **Mikrosaniye altı güvenlik ve kuyruk hızı** | `heav3ns-micro queue-bench && heav3ns-micro resilience-bench` | `66,805` kuyruğa alma/sn, `5.49M` bütçe işlemi/sn, `14,095` dayanıklı CRC32 WAL çerçevesi/sn |
| **5** | **Tam Rust birim ve saldırganlık test paketi** | `cargo test --lib --quiet` | Her güvenlik halkasını, yedek geçişi ve çökme kurtarmayı kapsayan **`576 passed, 0 failed`** |

### "Bir Dakika — Beni Neden Durdurdu?" (Dostane Korkuluk Çözücü)

| Ne Oldu? | Neden Durdu? (Sizi Koruyor) | 1 Adımlık Çözüm |
| :--- | :--- | :--- |
| **Düzenleme `Plan` modunda engellendi** | `Plan` sıkı "Bak, Dokunma" keşif modudur | `Accept Edits` veya `Auto-Review` moduna geçmek için `Shift+Tab` tuşlarına basın |
| **`.env` / `~/.ssh` / `~/.aws` engellendi** | Gizli bilgi koruması özel kimlik bilgilerinin makinenizden çıkmasını engeller | Gizli dosyaları yerel olarak kendiniz inceleyin veya sahte test verileri (`mock fixtures`) verin |
| **"Eskimiş okuma" düzenlemesi reddedildi** | Yapay zekânın son okumasından bu yana dosya diskte değişti (üzerine yazma yok!) | Yapay zekânın güncel dosyayı yeniden okumasını sağlayın veya beklenmedikse `/undo` çalıştırın |
| **Proje dışındaki yol reddedildi** | Yalıtım, çalışma alanınızın dışına `../` veya sembolik bağ kaçışlarını önler | Hedef dosyaları etkin çalışma alanı klasörünüzün içinde tutun |
| **Ekran tıklaması değişiklik olmadığını bildirdi** | Çift kontrollü doğrulama arayüzün yanıt vermediğini fark etti (ör. açılır pencere) | Engelleyen iletişim kutusunu kapatın veya ajanın temiz biçimde toparlanmasına izin verin |

---

## 🧩 İnsanların `HEAV3NS-MICRO`'yu Benimseme Biçimleri

| Kim Benimsiyor? | Gündelik Senaryo | Çalıştırmanın En İyi Yolu |
| :--- | :--- | :--- |
| **Bireysel ve Bağımsız Geliştiriciler** | Bir Electron sarmalayıcısı için `$20+/ay` ödemeden hızlıca özellik geliştirmek ve kodu yeniden düzenlemek | `MEOWACC-VS` Classic (VS Code'da `$0`) veya `heav3ns-micro` CLI |
| **Startuplar ve Ürün Stüdyoları** | 5–15 mühendisi tek bir sabit faturayla hızlı yerel kokpitler ve paralel sürülerle donatmak | `MEOWACC` Native Mac (15 koltuk için `$39/mo` Small Studio) |
| **QA ve Masaüstü Otomasyonu** | Kararsız `8.5 s` betikler olmadan tarayıcı ve macOS iş akışlarını güvenle otomatikleştirmek | Yerel Mac CUA (`13.45 ms` görüş) veya `heav3ns-micro mcp` (`29` araç) |
| **Önce Güvenlik Diyen ve Hava Boşluklu Ekipler** | Hassas kodlar üzerinde sıfır dış ağ çağrısıyla yerel modelleri (Ollama/vLLM) çalıştırmak | `heav3ns-micro --local-only --provider ollama` |
| **Açık Kaynak Sürdürücüleri** | Büyük depoları temiz, öngörülebilir ve ilk kez katkı yapacaklar için davetkâr tutmak | `cargo test --lib`, `heav3ns-micro --flight` ve `heav3ns-micro doctor` |
| **Araç ve Editör Entegratörleri** | Mevcut IDE'lerin veya CI boru hatlarının içine deterministik, sanal alanlı bir ajan motoru gömmek | `heav3ns-micro mcp` (JSON-RPC 2.0) veya `heav3ns-micro stdio` |

---

## Lisans

**Apache Lisansı, Sürüm 2.0** kapsamında lisanslanmıştır. Tam koşullar için [`LICENSE`](../../LICENSE) dosyasına bakın.
