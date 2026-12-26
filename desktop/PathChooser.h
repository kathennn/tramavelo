#pragma once

#include <QObject>
#include <QPointer>
#include <QUrl>

class QDialog;
class QWindow;

class PathChooser final : public QObject {
    Q_OBJECT
public:
    using QObject::QObject;
    Q_INVOKABLE void open(int operation, QWindow *parent);

signals:
    void pathConfirmed(int operation, const QUrl &path);

private:
    QPointer<QDialog> dialog_;
};
