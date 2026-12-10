import Foundation
import GlassboxCore

extension GlassboxError {
    /// The human-readable message carried by every case.
    var message: String {
        switch self {
        case .NotFound(let message),
             .InvalidInput(let message),
             .AlreadyExists(let message),
             .GitUnavailable(let message),
             .CloneFailed(let message),
             .BinaryFile(let message),
             .Agent(let message),
             .Internal(let message):
            message
        case .FileTooLarge(let message, _, _):
            message
        }
    }
}

extension Error {
    /// A message suitable for showing to the user.
    var userMessage: String {
        if let error = self as? GlassboxError {
            let message = error.message
            return message.prefix(1).uppercased() + message.dropFirst()
        }
        return localizedDescription
    }
}
