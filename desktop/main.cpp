#include "Workbench.h"
#include "Assistant.h"
#include "PathChooser.h"
#include "LocalBridge.h"

#include <QCommandLineOption>
#include <QCommandLineParser>
#include <QApplication>
#include <QDir>
#include <QIcon>
#include <QLocale>
#include <QQmlApplicationEngine>
#include <QQuickStyle>
#include <QQuickWindow>
#include <QSGRendererInterface>
#include <QTranslator>
#include <QVariant>

#ifdef TRAMAVELO_ENABLE_SMOKE
bool startSmoke(Workbench &, LocalBridge &, QQuickWindow &, const QString &);
#endif

int main(int argc, char *argv[]) {
    QApplication app(argc, argv);
    QCoreApplication::setOrganizationName("Tramavelo");
    QCoreApplication::setApplicationName("TramaveloDesktop");
    QGuiApplication::setWindowIcon(QIcon(":/qt/qml/Tramavelo/Desktop/logo.png"));
    QCommandLineParser parser;
    const QCommandLineOption safe("software", "Draw the Qt interface by software instead of using the normal graphics backend.");
    parser.addOption(safe);
#ifdef TRAMAVELO_ENABLE_SMOKE
    const QCommandLineOption verify("smoke-test", "Run a local desktop validation in an empty output folder.", "directory");
    parser.addOption(verify);
#endif
    parser.addHelpOption();
    parser.addPositionalArgument("project", "Optional local Tramavelo timeline JSON.");
    parser.process(app);
    const bool useSoftware = parser.isSet(safe) || qEnvironmentVariable("QT_QUICK_BACKEND") == "software";
    if (useSoftware) QQuickWindow::setGraphicsApi(QSGRendererInterface::Software);
    QQuickStyle::setStyle("Fusion");
    Workbench studio(useSoftware);
    Assistant assistant(studio);
    PathChooser pathChooser;
    LocalBridge localBridge(studio);
    QTranslator translator, qtTranslator, controlsTranslator;
    const QDir appDir(QCoreApplication::applicationDirPath());
#ifdef Q_OS_MACOS
    const QString qtTranslations = appDir.absoluteFilePath("../Resources/translations");
#else
    const QString qtTranslations = appDir.absoluteFilePath("../translations");
#endif
    QQmlApplicationEngine engine;
    auto translate = [&] {
        app.removeTranslator(&translator);
        app.removeTranslator(&qtTranslator);
        app.removeTranslator(&controlsTranslator);
        QLocale::setDefault(QLocale(studio.language()));
        if (studio.language() == "es") {
            if (qtTranslator.load("qtbase_es.qm", qtTranslations)) app.installTranslator(&qtTranslator);
            if (controlsTranslator.load("qtdeclarative_es.qm", qtTranslations)) app.installTranslator(&controlsTranslator);
            if (translator.load(":/i18n/tramavelo_es.qm")) app.installTranslator(&translator);
        }
        engine.retranslate();
    };
    translate();
    QObject::connect(&studio, &Workbench::languageChanged, &engine, translate);
    engine.setInitialProperties({{"studio", QVariant::fromValue(&studio)}, {"assistant", QVariant::fromValue(&assistant)}, {"pathChooser", QVariant::fromValue(&pathChooser)}, {"localBridge", QVariant::fromValue(&localBridge)}});
    engine.loadFromModule("Tramavelo.Desktop", "Main");
    if (engine.rootObjects().isEmpty()) return 1;
#ifdef TRAMAVELO_ENABLE_SMOKE
    if (parser.isSet(verify)) {
        auto *window = qobject_cast<QQuickWindow *>(engine.rootObjects().front());
        if (!window || !startSmoke(studio, localBridge, *window, parser.value(verify))) return 2;
        return app.exec();
    }
#endif
    if (!parser.positionalArguments().isEmpty()) studio.openProject(QUrl::fromLocalFile(parser.positionalArguments().first()));
    return app.exec();
}
