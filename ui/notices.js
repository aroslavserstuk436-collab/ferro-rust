// Conversion workers return Ukrainian strings. Keep their exact text for the Ukrainian UI.
// The English UI translates only known messages; filenames and unknown details stay intact.
(() => {
  'use strict';
  const messages = new Map([
    ['Вхідний файл переміщено або видалено.', 'The source file was moved or deleted.'],
    ['Неможливо створити файл. Змініть папку збереження.', 'Could not create the file. Choose a different output folder.'],
    ['Для цього файлу формат недоступний.', 'This file cannot be converted to the selected format.'],
    ['Не вдалося обробити файл. Перевірте його вміст або виберіть інший формат.', 'Could not process this file. Check its contents or choose a different format.'],
    ['Для цього файлу бракує оперативної пам’яті.', 'Not enough memory to process this file.'],
    ['Доступ заборонено. Закрийте файл або змініть папку збереження.', 'Access denied. Close the file or change the output folder.'],
    ['На диску немає вільного місця.', 'The disk is full.'],
    ['Недостатньо вільного місця на диску.', 'There is not enough free disk space.'],
    ['Немає доступу до файлу або папки збереження.', 'Cannot access the file or the output folder.'],
    ['Немає доступу до вхідного файлу.', 'Cannot access the source file.'],
    ['Перетворення в цей формат недоступне.', 'Conversion to this format is unavailable.'],
    ['Оберіть іншу назву для результату.', 'Choose a different output filename.'],
    ['Оберіть інше місце для збереження результату.', 'Choose a different output folder.'],

    ['Архів завеликий для безпечної обробки.', 'The archive exceeds the safe processing limit.'],
    ['Не вдалося прочитати архів. Перевірте формат, цілісність і наявність пароля.', 'Cannot read the archive. Check its format and whether it is damaged or password-protected.'],
    ['Не вдалося записати архів. Перевірте вільне місце та папку збереження.', 'Could not save the archive. Check the available disk space and the output folder.'],
    ['Архів містить посилання або спеціальні файли. Для безпеки обробку зупинено.', 'Conversion stopped because the archive contains links or special files.'],
    ['В архіві є небезпечні або несумісні з Windows шляхи.', 'The archive contains unsafe paths or paths incompatible with Windows.'],
    ['Захищені паролем архіви не підтримуються.', 'Password-protected archives are unsupported.'],
    ['Це перетворення архіву недоступне.', 'This archive conversion is unavailable.'],
    ['В архіві є файли з однаковими іменами.', 'The archive contains duplicate filenames.'],

    ['Розпакований документ завеликий для обробки.', 'The unpacked document is too large to process.'],
    ['Цей документ захищено паролем.', 'This document is password-protected.'],
    ['Документ містить занадто великий вкладений файл.', 'An embedded file in this document is too large.'],
    ['Вбудовані визначення DTD у документах не підтримуються.', 'Embedded DTD declarations are unsupported.'],
    ['Файл не схожий на текст. Спробуйте зберегти його в UTF-8.', 'Cannot read the file as text. Try saving it in UTF-8.'],
    ['Файл RTF пошкоджено або він має інший формат.', 'This RTF file is damaged or uses another format.'],
    ['Структура RTF занадто складна.', 'The RTF structure is too complex to process.'],
    ['Файл DOC завеликий. Розділіть його на частини.', 'The DOC file is too large. Split it into smaller documents.'],
    ['Не вдалося прочитати структуру DOC. Підтримуються документи Word 97–2003 без пароля.', 'Cannot read the DOC structure. Use a Word 97–2003 document without a password.'],
    ['Завеликий потік тексту в DOC.', 'The DOC text stream is too large.'],
    ['Документ DOC зашифровано. Спочатку збережіть копію без пароля.', 'The DOC file is encrypted. Save a copy without a password first.'],
    ['Забагато тексту в DOC. Розділіть його на частини.', 'The DOC file contains too much text. Split it into smaller documents.'],
    ['Непідтримувана структура документа Word.', 'This Word document structure is unsupported.'],
    ['Таблиця має забагато клітинок для друку.', 'The table has too many cells to print.'],
    ['У презентації немає слайдів.', 'The presentation has no slides.'],
    ['Не вдалося відкрити PDF. Перевірте, чи він цілий і чи немає пароля.', 'Cannot open this PDF. Check whether it is damaged or password-protected.'],
    ['У PDF немає сторінок.', 'This PDF has no pages.'],
    ['Завелика сторінка PDF. Зменште масштаб.', 'The PDF page is too large. Reduce the image scale.'],
    ['Презентація завелика. Зменште масштаб або розділіть PDF.', 'The presentation is too large. Reduce the image scale or split the PDF.'],
    ['Кожна сторінка стала окремим слайдом-зображенням. Текст не можна редагувати.', 'Each page is an image on its own slide. The text cannot be edited.'],
    ['Збережено лише першу сторінку. Для всіх сторінок виберіть ZIP.', 'Saved the first page only. Choose ZIP to export every page.'],
    ['Забагато тексту у PDF. Розділіть документ на частини.', 'This PDF contains too much text. Split it into smaller documents.'],
    ['У PDF немає текстового шару. Для сканів потрібне розпізнавання тексту.', 'This PDF has no text layer. Run text recognition (OCR) on scanned pages first.'],
    ['Вилучено текст без зображень і початкової верстки.', 'Extracted the text without images or the original layout.'],
    ['Сторінки без текстового шару вставлено як зображення. Текст на них не редагується.', 'Pages without a text layer were inserted as images. Their text is not editable.'],
    ['Це перетворення документа не підтримується.', 'This document conversion is unsupported.'],
    ['З DOC перенесено основний текст без початкового оформлення, зображень і макросів.', 'Imported the main DOC text without the original formatting, images or macros.'],
    ['Оформлення слайдів наближене. Анімації й окремі об’єкти не перенесено.', 'The slide layout is approximate. Animations and some objects were omitted.'],
    ['Текстовий документ завеликий. Розділіть його на частини.', 'The text file is too large. Split it into smaller files.'],
    ['Документ не містить доступного тексту для цього перетворення.', 'This document has no readable text for this conversion.'],
    ['Документ завеликий. Розділіть його на частини.', 'The document is too large. Split it into smaller documents.'],
    ['Збережено текст без зображень і початкової верстки.', 'Saved the text without images or the original layout.'],
    ['Деякі зображення чи об’єкти не вдалося перенести.', 'Some images or objects could not be transferred.'],
    ['Збережено основний вміст. Складне оформлення може відрізнятися.', 'Saved the main content. Complex formatting may differ.'],
    ['Документ пошкоджено, зашифровано або його формат не відповідає розширенню.', 'The document is damaged, encrypted or has an incorrect extension.'],
    ['Не вдалося прочитати розмітку або кодування документа.', 'Cannot read the document markup or encoding.'],

    ['Файл містить некоректне кодування.', 'The file contains invalid encoded data.'],
    ['Відновлено байти. Розширення BIN можна змінити на початкове, якщо воно відоме.', 'Restored the original bytes. If you know the original extension, replace BIN with it.'],
    ['Розмір моделі перевищує 300 МБ.', 'The model exceeds 300 MB.'],
    ['Не вдалося прочитати геометрію. Виберіть модель із вбудованими даними, без зовнішніх файлів.', 'Cannot read the geometry. Choose a model with all data embedded in one file.'],
    ['Збережено геометрію. Текстури, матеріали, анімація й структура сцени можуть змінитися.', 'Saved the geometry. Textures, materials, animation and the scene structure may change.'],

    ['Збережено перший кадр відео.', 'Saved the first video frame.'],
    ['У файлі немає аудіодоріжки.', 'The file has no audio track.'],
    ['Відеодоріжку не знайдено.', 'No video track was found.'],
    ['FFmpeg не зміг обробити файл. Перевірте, чи він відтворюється, або виберіть інший формат.', 'FFmpeg could not process the file. Check that it plays or choose a different format.'],

    ['Забагато даних. Розділіть файл на менші частини.', 'There is too much data. Split the file into smaller parts.'],
    ['Не вдалося прочитати записи. Перевірте формат файлу.', 'Cannot read the records. Check the file format.'],
    ['Збережено заголовки й текст листів без вкладень і зовнішнього вмісту.', 'Saved email headers and text without attachments or external content.'],
    ['Збережено записи календаря без нагадувань. Події, що повторюються, подано одним записом.', 'Saved calendar entries without reminders. Recurring events appear once each.'],
    ['Збережено основні поля контактів без фотографій і вкладень.', 'Saved the main contact fields without photos or attachments.'],

    ['SVG завеликий. Максимум 16 МБ без стиснення.', 'The SVG exceeds the 16 MB uncompressed limit.'],
    ['SVG із зовнішніми сутностями не підтримується.', 'SVG files with external entities are unsupported.'],
    ['Файл не містить SVG.', 'The file contains no SVG data.'],
    ['Полотно SVG завелике. Зменште його розміри.', 'The SVG canvas is too large. Reduce its dimensions.'],
    ['Не вдалося прочитати зображення. Перевірте його формат і вміст.', 'Cannot read the image. Check its format and contents.'],
    ['Зображення завелике для обробки.', 'The image is too large to process.'],
    ['Не вдалося зберегти зображення у вибраному форматі.', 'Could not save the image in the selected format.'],
    ['Після масштабування зображення завелике.', 'The scaled image is too large. Reduce the image scale.'],
    ['Забагато кадрів для цієї операції. Виберіть відео або формат одного кадру.', 'Too many frames for this operation. Choose a video or single-frame image format.'],
    ['Кадри потребують забагато пам’яті.', 'There is not enough memory for these frames.'],
    ['Збережено лише перший кадр або сторінку.', 'Saved only the first frame or page.'],

    ['Файл субтитрів завеликий для обробки.', 'The subtitle file is too large to process.'],
    ['Не вдалося прочитати часові мітки субтитрів. Перевірте формат файлу.', 'Cannot read the subtitle timestamps. Check the file format.'],
    ['Збережіть субтитри в кодуванні UTF-8 або UTF-16.', 'Save the subtitles in UTF-8 or UTF-16.'],
    ['Очікується текстовий файл субтитрів.', 'Choose a text-based subtitle file.'],
    ['Для безпеки субтитри з XML-сутностями не обробляються.', 'Conversion stopped because the subtitles contain XML entities.'],
    ['Помилка структури XML у файлі субтитрів.', 'The subtitle file has invalid XML.'],
    ['Таке перетворення субтитрів недоступне.', 'This subtitle conversion is unavailable.'],
    ['Збережено лише текст без часових міток.', 'Saved the text without timestamps.'],
    ['У LRC збережено час початку кожної репліки.', 'Saved each line’s start time in LRC.'],
    ['Час завершення реплік визначено за наступними мітками.', 'Line end times were inferred from the following timestamps.'],
    ['Збережено текст і часові мітки без вихідних стилів та позицій.', 'Saved text and timestamps without the original styling or positioning.'],

    ['Завеликий файл або таблиця. Спробуйте розділити дані на менші файли.', 'The file or table is too large. Try splitting the data into smaller files.'],
    ['Збережено значення клітинок без макросів, оформлення й активних формул.', 'Saved cell values without macros, formatting or live formulas.'],
    ['Перший рядок використано як назви полів.', 'Used the first row as field names.'],
    ['Для формул без обчисленого результату записано їхній текст.', 'Formulas with no calculated result were saved as text.'],
    ['Приховані аркуші пропущено.', 'Skipped hidden sheets.'],
    ['XML із зовнішніми або вбудованими DTD не підтримується.', 'XML files with external or embedded DTDs are unsupported.'],
    ['Посилання на якорі YAML не підтримуються.', 'YAML anchor references are unsupported.'],
    ['У таблицю перенесено вміст вкладеного об’єкта.', 'Imported the contents of the nested object into the table.'],
    ['Дані містять символи, які формат XML не підтримує.', 'The data contains characters that XML cannot represent.'],
    ['Перед потенційними формулами додано апостроф для безпечного відкриття.', 'Added an apostrophe before potential formulas to keep them from running.'],
    ['Комірка містить неприпустимі символи або понад 32 767 символів для XLSX.', 'A cell contains invalid characters or exceeds the XLSX limit of 32,767 characters.'],
    ['У даних є символи, які не підтримує формат ODS.', 'The data contains characters that ODS cannot represent.'],
    ['Для експорту PDF потрібен шрифт Arial або Segoe UI.', 'PDF export requires Arial or Segoe UI.'],
    ['Завелика таблиця для PDF. Спробуйте CSV або XLSX.', 'The table is too large for PDF. Try CSV or XLSX.'],
    ['Ця пара форматів таблиць не підтримується.', 'This spreadsheet conversion is unsupported.'],
    ['У цьому файлі немає видимих аркушів із даними.', 'The file has no visible sheets containing data.'],
    ['Експортовано лише перший видимий аркуш.', 'Exported the first visible sheet only.'],
    ['Не вдалося прочитати текст або розпізнати роздільники. Спробуйте кодування UTF-8.', 'Cannot read the text or identify the delimiters. Try UTF-8 encoding.'],

    ['Невідомий формат.', 'Unknown format.'],
    ['Не вдалося завершити конвертацію. Спробуйте інший формат.', 'Conversion failed. Try another format.'],
    ['Папка недоступна. Виберіть іншу папку збереження.', 'The folder is unavailable. Choose a different output folder.'],
    ['Немає прав на запис у цю папку. Змініть папку збереження.', 'No write permission. Choose a different output folder.'],
    ['Задовгий шлях. Спробуйте коротшу назву або іншу папку.', 'The path is too long. Try a shorter name or another folder.'],
    ['Не вдалося записати результат. Перевірте папку й вільне місце.', 'Unable to save the result. Check the folder and available disk space.'],
    ['Файлу більше немає в збереженій історії.', 'This file is no longer in the saved history.'],
    ['Файл переміщено або видалено.', 'The file was moved or deleted.'],
    ['Для змінених або невідомих файлів виберіть «Показати в папці».', 'Use Show in folder for changed or unrecognized files.'],
    ['Програма для відкриття файлу недоступна. Скористайтеся папкою.', 'No associated app could open the file. Use Show in folder.'],

    ['Аркуш 1', 'Sheet 1'], ['Електронна пошта', 'Email'], ['День народження', 'Birthday']
  ]);
  function translate(text) {
    const one = messages.get(text);
    if (one) return one;
    // These templates include file-format names and source coordinates.
    const expanded = text
      .replace(/^Цей шрифт має контури (TTF|OTF)\. Виберіть (TTF|OTF) для розпакування\.$/, 'This font uses $1 outlines. Select $2 to unpack it.')
      .replace(/^Помилка в JSON, рядок (\d+), позиція (\d+)\.$/, 'Invalid JSON at line $1, column $2.')
      .replace(/^Не вдалося перетворити дані ([A-Z0-9]+)\. Перевірте вміст файлу\.$/, 'Could not convert the $1 data. Check the file contents.')
      .replace(/^Помилка читання або запису таблиці\. Перевірте формат ([A-Z0-9]+) і захист файлу\.$/, 'Cannot read or write the table. Check the $1 format and file protection.')
      .replace(/^Пропущено папки або недоступні файли · (\d+)$/, 'Skipped folders or inaccessible files · $1')
      .replace(/^Не вдалося виконати дію\. /, 'Unable to complete the action. ')
      .replace(/^Стовпець (\d+)$/, 'Column $1')
      .replace(/^Стовпці (\d+)–(\d+) із (\d+)$/, 'Columns $1–$2 of $3')
      .replace(/^Сторінка (\d+)$/, 'Page $1');
    if (expanded !== text) return expanded;
    // Spreadsheet exports may join several independent warnings in any order.
    return text.split(/(?<=\.)\s+/u).map(part => messages.get(part) || part).join(' ');
  }
  window.ferroNotice = (text, lang) => {
    if (lang !== 'en' || typeof text !== 'string' || !/[А-Яа-яЄІЇҐєіїґ]/u.test(text)) return text;
    return translate(text);
  };
})();

