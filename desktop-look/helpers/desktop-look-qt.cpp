// desktop-look-qt <scale> <button height> [<toolbar icon size, 0 the style's> [under [light|dark]]]: Qt-drawn controls to stdout, "image" headers + RGBA.

#include <QApplication>
#include <QFile>
#include <QHash>
#include <QStandardPaths>
#include <QIcon>
#include <QImage>
#include <QPainter>
#include <QStyle>
#include <QStyleOptionButton>
#include <QStyleOptionTab>
#include <QStyleOptionToolButton>
#include <QTabBar>
#include <cstdio>

static double scale = 1;

static void put(const QByteArray &name, const QImage &drawn) {
    QImage image = drawn.convertToFormat(QImage::Format_RGBA8888);
    std::printf("image %s %d %d\n", name.constData(), image.width(), image.height());
    std::fflush(stdout);
    // 4 bytes a pixel: no padding at the ends of lines.
    std::fwrite(image.constBits(), 1, image.sizeInBytes(), stdout);
}

// A control `size` logical pixels large, drawn by `draw`.
template <typename Draw> static QImage drawn(QSize size, Draw draw) {
    QImage image(size * scale, QImage::Format_ARGB32_Premultiplied);
    image.setDevicePixelRatio(scale);
    image.fill(Qt::transparent);
    QPainter painter(&image);
    painter.setRenderHint(QPainter::Antialiasing);
    draw(painter);
    painter.end();
    return image;
}

enum State { Normal, Hovered, Pressed, Disabled };
static const char *const STATES[] = {"normal", "hovered", "pressed", "disabled"};

// As a widget in an active window sets it.
static void set_state(QStyleOption &option, State state, const QPalette &palette) {
    option.palette = palette;
    option.direction = Qt::LeftToRight;
    option.state = QStyle::State_Active;
    if (state == Disabled) {
        option.palette.setCurrentColorGroup(QPalette::Disabled);
    } else {
        option.palette.setCurrentColorGroup(QPalette::Active);
        option.state |= QStyle::State_Enabled;
    }
    if (state == Hovered) option.state |= QStyle::State_MouseOver;
}

// An image's left end, a middle strip the app stretches and its right end.
static void put_cut(const QByteArray &name, const QImage &image) {
    int width = image.width(), height = image.height(), end = height / 2, strip = 4;
    put(name + ".left", image.copy(0, 0, end, height));
    put(name + ".middle", image.copy(width / 2 - strip / 2, 0, strip, height));
    put(name + ".right", image.copy(width - end, 0, end, height));
}

// How tall the icon theme draws its toolbar glyphs inside the `size` slot (Breeze: 16 in 22).
static int glyph(int size) {
    int tallest = 0;
    for (const char *name : {"document-new", "edit-delete", "mail-reply-sender", "folder"}) {
        QImage image = QIcon::fromTheme(name).pixmap(size, size).toImage().convertToFormat(QImage::Format_ARGB32);
        int top = image.height(), bottom = -1;
        for (int y = 0; y < image.height(); y++)
            for (int x = 0; x < image.width(); x++)
                if (qAlpha(image.pixel(x, y))) top = qMin(top, y), bottom = qMax(bottom, y);
        tallest = qMax(tallest, bottom - top + 1);
    }
    return tallest ? tallest : size;
}

// Breeze Light's or Dark's colours as KDE's platform theme sets them, for the other look than the desktop's.
static bool scheme_palette(bool dark, QPalette &palette) {
    QString path = QStandardPaths::locate(QStandardPaths::GenericDataLocation, dark ? "color-schemes/BreezeDark.colors" : "color-schemes/BreezeLight.colors");
    QFile file(path);
    if (path.isEmpty() || !file.open(QIODevice::ReadOnly)) return false;
    QHash<QString, QColor> colors;
    QString group;
    while (!file.atEnd()) {
        QString line = QString::fromUtf8(file.readLine()).trimmed();
        if (line.startsWith('[')) group = line;
        else if (int at = line.indexOf('='); at > 0) {
            QStringList rgb = line.mid(at + 1).split(',');
            if (rgb.size() >= 3) colors.insert(group + line.left(at), QColor(rgb[0].toInt(), rgb[1].toInt(), rgb[2].toInt()));
        }
    }
    auto color = [&](const char *set, const char *key) { return colors.value(QString("[Colors:%1]%2").arg(set, key)); };
    if (!color("Window", "BackgroundNormal").isValid()) return false;
    for (auto group : {QPalette::Active, QPalette::Inactive, QPalette::Disabled}) {
        bool off = group == QPalette::Disabled;
        auto text = [&](const char *set) { return color(set, off ? "ForegroundInactive" : "ForegroundNormal"); };
        palette.setColor(group, QPalette::Window, color("Window", "BackgroundNormal"));
        palette.setColor(group, QPalette::WindowText, text("Window"));
        palette.setColor(group, QPalette::Base, color("View", "BackgroundNormal"));
        palette.setColor(group, QPalette::AlternateBase, color("View", "BackgroundAlternate"));
        palette.setColor(group, QPalette::Text, text("View"));
        palette.setColor(group, QPalette::Button, color("Button", "BackgroundNormal"));
        palette.setColor(group, QPalette::ButtonText, text("Button"));
        palette.setColor(group, QPalette::Highlight, color("Selection", "BackgroundNormal"));
        palette.setColor(group, QPalette::HighlightedText, color("Selection", "ForegroundNormal"));
        palette.setColor(group, QPalette::ToolTipBase, color("Tooltip", "BackgroundNormal"));
        palette.setColor(group, QPalette::ToolTipText, color("Tooltip", "ForegroundNormal"));
        palette.setColor(group, QPalette::Link, color("View", "ForegroundLink"));
        palette.setColor(group, QPalette::LinkVisited, color("View", "ForegroundVisited"));
        QColor button = color("Button", "BackgroundNormal");
        palette.setColor(group, QPalette::Light, button.lighter(150));
        palette.setColor(group, QPalette::Midlight, button.lighter(115));
        palette.setColor(group, QPalette::Mid, button.darker(130));
        palette.setColor(group, QPalette::Dark, button.darker(200));
        palette.setColor(group, QPalette::Shadow, QColor(0, 0, 0));
    }
    return true;
}

// Push buttons `height` high, plain and default, each state four times as wide as high.
static void push_buttons(QStyle *style, const QPalette &palette, int height, const QByteArray &prefix) {
    QSize button(height * 4, height);
    for (bool is_default : {false, true}) {
        for (State state : {Normal, Hovered, Pressed, Disabled}) {
            QStyleOptionButton option;
            set_state(option, state, palette);
            option.state |= state == Pressed ? QStyle::State_Sunken : QStyle::State_Raised;
            if (is_default) option.features |= QStyleOptionButton::DefaultButton;
            option.rect = QRect(QPoint(), button);
            QImage image = drawn(button, [&](QPainter &painter) {
                style->drawControl(QStyle::CE_PushButtonBevel, &option, &painter, nullptr);
            });
            put_cut(prefix + (is_default ? "default." : "plain.") + STATES[state], image);
        }
    }
}

int main(int argc, char **argv) {
    qputenv("QT_QPA_PLATFORM", "offscreen");
    // The KDE platform theme reads the user's style, colours and fonts.
    if (qEnvironmentVariableIsEmpty("QT_QPA_PLATFORMTHEME")) qputenv("QT_QPA_PLATFORMTHEME", "kde");
    QApplication app(argc, argv);
    if (argc < 3) {
        std::fprintf(stderr, "usage: desktop-look-qt <scale> <button height> [<toolbar icon size> [under [light|dark]]]\n");
        return 2;
    }
    // Qt has set the user's locale: a decimal comma would cut "1.25" short.
    scale = QByteArray(argv[1]).toDouble();
    int button_height = QByteArray(argv[2]).toInt();
    if (scale <= 0 || button_height <= 0) return 2;
    int toolbar_icon = argc > 3 ? QByteArray(argv[3]).toInt() : 0;
    bool under = argc > 4 && QByteArray(argv[4]) == "under";
    QStyle *style = app.style();
    QPalette palette = app.palette();
    if (argc > 5) {
        bool dark = QByteArray(argv[5]) == "dark";
        if ((palette.color(QPalette::Window).lightness() < 128) != dark && scheme_palette(dark, palette)) app.setPalette(palette);
    }

    std::printf("desktop-look-qt 1\nstyle %s\n", qPrintable(style->name()));
    std::printf("dark %d\n", palette.color(QPalette::Window).lightness() < 128 ? 1 : 0);
    QSize indicator(style->pixelMetric(QStyle::PM_IndicatorWidth), style->pixelMetric(QStyle::PM_IndicatorHeight));
    std::printf("indicator %d %d\n", indicator.width(), indicator.height());

    for (bool on : {false, true}) {
        for (State state : {Normal, Hovered, Pressed, Disabled}) {
            QStyleOptionButton option;
            set_state(option, state, palette);
            option.state |= on ? QStyle::State_On : QStyle::State_Off;
            if (state == Pressed) option.state |= QStyle::State_Sunken;
            option.rect = QRect(QPoint(), indicator);
            QImage image = drawn(indicator, [&](QPainter &painter) {
                style->drawPrimitive(QStyle::PE_IndicatorCheckBox, &option, &painter, nullptr);
            });
            put(QByteArray("checkbox.") + (on ? "on." : "off.") + STATES[state], image);
        }
    }

    push_buttons(style, palette, button_height, "button.");
    // A toolbar's flat button (QToolButton, auto-raised), cut as the push button is, plus its size
    // with the toolbar's icons and text beside them.
    {
        QStyleOptionToolButton option;
        option.toolButtonStyle = under ? Qt::ToolButtonTextUnderIcon : Qt::ToolButtonTextBesideIcon;
        int icon = toolbar_icon > 0 ? toolbar_icon : style->pixelMetric(QStyle::PM_ToolBarIconSize);
        option.iconSize = QSize(icon, icon);
        option.text = "Tool";
        option.subControls = QStyle::SC_ToolButton;
        set_state(option, Normal, palette);
        QFontMetrics metrics(app.font());
        // As QToolButton::sizeHint lays them out.
        int text = metrics.horizontalAdvance(option.text);
        QSize contents = under ? QSize(qMax(icon, text), icon + 4 + metrics.height()) : QSize(icon + 4 + text, qMax(icon, metrics.height()));
        QSize tool = style->sizeFromContents(QStyle::CT_ToolButton, &option, contents, nullptr);
        std::printf("size toolbutton.height %d\nsize toolbutton.icon %d\nsize toolbutton.inset %d\nsize toolbutton.glyph %d\nsize toolbutton.under %d\n", tool.height(), icon, (tool.width() - contents.width()) / 2, glyph(icon), under);
        QSize size(tool.height() * 4, tool.height());
        option.text = QString();
        option.iconSize = QSize();
        option.rect = QRect(QPoint(), size);
        for (bool on : {false, true}) {
            for (State state : {Normal, Hovered, Pressed, Disabled}) {
                set_state(option, state, palette);
                option.state |= QStyle::State_AutoRaise;
                if (on) option.state |= QStyle::State_On;
                if (state == Hovered) option.state |= QStyle::State_Raised;
                if (state == Pressed) option.state |= QStyle::State_Sunken | QStyle::State_MouseOver;
                option.activeSubControls = state == Pressed ? QStyle::SC_ToolButton : QStyle::SC_None;
                QImage image = drawn(size, [&](QPainter &painter) {
                    style->drawComplexControl(QStyle::CC_ToolButton, &option, &painter, nullptr);
                });
                put_cut(QByteArray(on ? "button.tool_on." : "button.tool.") + STATES[state], image);
            }
        }
        // Push buttons as tall, for a toolbar's.
        push_buttons(style, palette, tool.height(), "button.tall.");
    }
    // A tab's close button, as QTabBar's: raised under the pointer, sunken pressed.
    QSize close(style->pixelMetric(QStyle::PM_TabCloseIndicatorWidth), style->pixelMetric(QStyle::PM_TabCloseIndicatorHeight));
    for (State state : {Normal, Hovered, Pressed, Disabled}) {
        QStyleOption option;
        set_state(option, state, palette);
        option.state |= QStyle::State_AutoRaise;
        if (state == Hovered) option.state |= QStyle::State_Raised;
        if (state == Pressed) option.state |= QStyle::State_Sunken;
        option.rect = QRect(QPoint(), close);
        QImage image = drawn(close, [&](QPainter &painter) {
            style->drawPrimitive(QStyle::PE_IndicatorTabClose, &option, &painter, nullptr);
        });
        put(QByteArray("tabclose.") + STATES[state], image);
    }
    // Tabs as a QTabWidget's bar has them: each state cut into ends and a middle strip, plus sizes.
    {
        QTabBar bar;
        QStyleOptionTab option;
        option.initFrom(&bar);
        option.text = "Tab";
        option.shape = QTabBar::RoundedNorth;
        option.position = QStyleOptionTab::Middle;
        QSize tab = style->sizeFromContents(QStyle::CT_TabBarTab, &option, QSize(option.fontMetrics.horizontalAdvance("Tab"), option.fontMetrics.height()), &bar);
        int height = tab.height(), width = height * 3, full = width + height * 2;
        static const char *const NAMES[] = {"normal", "hovered", "selected"};
        for (int i = 0; i < 3; i++) {
            set_state(option, i == 1 ? Hovered : Normal, palette);
            if (i == 2) option.state |= QStyle::State_Selected;
            option.rect = QRect(0, 0, width, height);
            QImage image = drawn(QSize(full, height), [&](QPainter &painter) {
                QStyleOptionTabBarBase base;
                base.initFrom(&bar);
                base.shape = QTabBar::RoundedNorth;
                base.rect = QRect(0, 0, full, height);
                base.tabBarRect = option.rect;
                base.selectedTabRect = i == 2 ? option.rect : QRect();
                style->drawPrimitive(QStyle::PE_FrameTabBarBase, &base, &painter, &bar);
                style->drawControl(QStyle::CE_TabBarTabShape, &option, &painter, &bar);
            });
            int span = width * scale + 0.5, end = height / 2. * scale + 0.5, strip = 4;
            QByteArray name = QByteArray("tab.") + NAMES[i];
            put(name + ".left", image.copy(0, 0, end, image.height()));
            put(name + ".middle", image.copy(span / 2 - strip / 2, 0, strip, image.height()));
            put(name + ".right", image.copy(span - end, 0, end, image.height()));
            if (i == 0) put("tabbar", image.copy(image.width() - int(height * scale), 0, strip, image.height()));
            QColor text = option.palette.color(QPalette::WindowText);
            std::printf("color %s %02x%02x%02x\n", name.constData(), text.red(), text.green(), text.blue());
        }
        // The narrowest tab the style allows, as an empty one is.
        QSize narrowest = style->sizeFromContents(QStyle::CT_TabBarTab, &option, QSize(0, option.fontMetrics.height()), &bar);
        std::printf("size tab.height %d\nsize tab.inset %d\nsize tab.min_width %d\n", height, style->pixelMetric(QStyle::PM_TabBarTabHSpace, &option, &bar) / 2, narrowest.width());
    }
    std::printf("end\n");
    return 0;
}
